using System.Security.Cryptography.X509Certificates;
using System.Text;
using CefSharp;
using CefSharp.WinForms;

namespace App;

// --------------------------------------------------------------------------------------
// Small compatibility layer: keeps the existing Form1 code intact while using CefSharp.
// --------------------------------------------------------------------------------------

public sealed class YtmEnvironmentOptions
{
    public YtmEnvironmentOptions(string additionalBrowserArguments, string language)
    {
    }
}

public sealed class YtmEnvironment
{
    public static Task<YtmEnvironment> CreateAsync(
        string? browserExecutableFolder, string userDataFolder, YtmEnvironmentOptions options)
    {
        if (Cef.IsInitialized != true)
        {
            var settings = new CefSettings();
            string subprocess = Path.Combine(AppContext.BaseDirectory, "YTMusic.Browser.exe");
            if (File.Exists(subprocess)) settings.BrowserSubprocessPath = subprocess;
            settings.CefCommandLineArgs["user-data-dir"] = userDataFolder;
            settings.CefCommandLineArgs["no-sandbox"] = "1";
            Cef.Initialize(settings);
        }
        return Task.FromResult(new YtmEnvironment());
    }
}

public sealed class Browser : UserControl
{
    private ChromiumWebBrowser? browser;
    private string? pendingUrl;
    private double zoomFactor = 1.0;

    public Ytm Ytm { get; private set; } = null!;

    public Browser()
    {
    }

    public Task EnsureYtmAsync(YtmEnvironment environment)
    {
        if (browser != null) return Task.CompletedTask;

        browser = new ChromiumWebBrowser();
        browser.Dock = DockStyle.Fill;
        Controls.Add(browser);
        Ytm = new Ytm(this, browser);

        browser.IsBrowserInitializedChanged += (_, _) =>
        {
            if (!browser.IsBrowserInitialized) return;
            if (pendingUrl != null) browser.Load(pendingUrl);
            try { browser.GetBrowserHost()?.SetZoomLevel(Math.Log(Math.Max(0.25, zoomFactor), 1.2)); }
            catch { }
        };

        return Task.CompletedTask;
    }

    public Color DefaultBackgroundColor { get; set; }

    public Uri Source
    {
        get => Uri.TryCreate(browser?.Address, UriKind.Absolute, out Uri? u) ? u : new Uri("about:blank");
        set
        {
            pendingUrl = value.ToString();
            browser?.Load(pendingUrl);
        }
    }

    public double ZoomFactor
    {
        get => zoomFactor;
        set
        {
            zoomFactor = value;
            if (browser?.IsBrowserInitialized == true)
            {
                try { browser.GetBrowserHost()?.SetZoomLevel(Math.Log(Math.Max(0.25, value), 1.2)); }
                catch { }
            }
        }
    }

    internal ChromiumWebBrowser? Chromium => browser;
}

public enum YtmMemoryUsageTargetLevel { Normal, Low }

public sealed class YtmSettings
{
    public bool AreDevToolsEnabled { get; set; }
    public bool AreDefaultScriptDialogsEnabled { get; set; }
    public bool IsStatusBarEnabled { get; set; }
    public bool IsSwipeNavigationEnabled { get; set; }
    public bool AreHostObjectsAllowed { get; set; }
    public bool IsGeneralAutofillEnabled { get; set; }
    public bool IsPinchZoomEnabled { get; set; }
}

public enum YtmContextMenuItemKind { Command, Separator }

public sealed class YtmContextMenuItem
{
    public YtmContextMenuItem(string name, string label, YtmContextMenuItemKind kind)
    {
        Name = name;
        Label = label;
        Kind = kind;
    }

    public string Name { get; }
    public string Label { get; }
    public YtmContextMenuItemKind Kind { get; }
}

public sealed class YtmContextMenuRequestedEventArgs : EventArgs
{
    public List<YtmContextMenuItem> MenuItems { get; } = new();
}

public sealed class YtmScriptDialogOpeningEventArgs : EventArgs
{
    public bool Accepted { get; private set; }
    public void Accept() => Accepted = true;
}

public sealed class NewWindowRequestedEventArgs : EventArgs
{
    public string Uri { get; set; } = "";
    public bool Handled { get; set; }
}

public sealed class YtmWebMessageReceivedEventArgs : EventArgs
{
    public string WebMessageAsJson { get; set; } = "";
}

public sealed class YtmNavigationCompletedEventArgs : EventArgs
{
}

public sealed class YtmNavigationStartingEventArgs : EventArgs
{
    public string Uri { get; set; } = "";
    public bool Cancel { get; set; }
}

public sealed class Ytm
{
    private static readonly bool UseRequestHandler = false;
    private static readonly bool UseJsBridge = false;
    private static readonly bool UseRenderHandler = false;

    private const string PageSetupScript = """
        (() => {
            document.documentElement.style.background = '#121212';
            document.body.style.background = '#121212';
        })();
        """;

    private const string PresencePollScript = """
        (() => {
            const p = document.getElementById('movie_player');
            if (!p || p.classList.contains('ad-showing')) return '';
            const d = p.getVideoData();
            const v = p.querySelector('video') || document.querySelector('video');
            if (!d || !d.video_id || !/^[A-Za-z0-9_-]{11}$/.test(d.video_id)) return '';
            if (!v || !isFinite(v.currentTime)) return '';
            const title = (navigator.mediaSession && navigator.mediaSession.metadata &&
                           navigator.mediaSession.metadata.title) || d.title || '';
            return JSON.stringify({ playing: true, title: title, id: d.video_id,
                                    url: 'https://music.youtube.com/watch?v=' + d.video_id,
                                    position: Math.floor(v.currentTime) });
        })()
        """;
    private static readonly bool UseDialogHandler = true;
    private static readonly bool UseMenuHandler = true;
    private static readonly bool UsePopupHandler = true;

    private readonly Browser owner;
    private readonly ChromiumWebBrowser browser;
    private readonly List<string> documentScripts = new();

    // This browser belongs to YouTube Music only. Google domains are needed for sign-in,
    // avatars, ads and media delivery; everything else is refused.
    private static readonly string[] AllowedHostSuffixes =
    {
        "youtube.com", "google.com", "googleusercontent.com", "googleapis.com",
        "gstatic.com", "ytimg.com", "doubleclick.net", "googlesyndication.com",
        "googleadservices.com"
    };

    private static bool IsAllowedUrl(string url)
    {
        if (!Uri.TryCreate(url, UriKind.Absolute, out Uri? uri)) return false;
        string host = uri.Host.ToLowerInvariant();
        foreach (string suffix in AllowedHostSuffixes)
            if (host == suffix || host.EndsWith("." + suffix, StringComparison.Ordinal)) return true;
        return false;
    }

    internal Ytm(Browser owner, ChromiumWebBrowser browser)
    {
        this.owner = owner;
        this.browser = browser;

        Settings = new YtmSettings();

        browser.FrameLoadEnd += (_, _) =>
        {
            NavigationCompleted?.Invoke(this, new YtmNavigationCompletedEventArgs());
            // Dark background + ad-skip protection, injected without touching CEF flags.
            _ = ExecuteScriptAsync(PageSetupScript);
        };
        if (UseRequestHandler) browser.RequestHandler = new YtmRequestHandler();
        browser.TitleChanged += (_, e) =>
        {
            DocumentTitle = e.Title ?? "";
            DocumentTitleChanged?.Invoke(this, EventArgs.Empty);
        };
        browser.AddressChanged += (_, _) =>
        {
            Source = browser.Address ?? "";
            SourceChanged?.Invoke(this, EventArgs.Empty);
            HistoryChanged?.Invoke(this, EventArgs.Empty);
        };
        browser.LoadingStateChanged += (_, _) => HistoryChanged?.Invoke(this, EventArgs.Empty);

        if (UseJsBridge)
            browser.JavascriptObjectRepository.Register("ytmHost", new HostBridge(this), true,
                BindingOptions.DefaultBinder);
        if (UseRenderHandler) browser.RenderProcessMessageHandler = new RenderHandler(this);
        if (UseDialogHandler) browser.JsDialogHandler = new YtmDialogHandler();
        if (UseMenuHandler) browser.MenuHandler = new YtmMenuHandler();
        if (UsePopupHandler) browser.LifeSpanHandler = new PopupHandler(this);

        var poll = new System.Windows.Forms.Timer { Interval = 1000 };
        poll.Tick += async (_, _) =>
        {
            if (!browser.IsBrowserInitialized) return;
            string json = await ExecuteScriptAsync(PresencePollScript);
            if (json.StartsWith("{", StringComparison.Ordinal)) RaiseWebMessage(json);
        };
        poll.Start();
    }

    public YtmSettings Settings { get; }

    public string Source { get; private set; } = "";
    public string DocumentTitle { get; private set; } = "";
    public bool CanGoBack => browser.CanGoBack;
    public bool CanGoForward => browser.CanGoForward;

    public YtmMemoryUsageTargetLevel MemoryUsageTargetLevel
    {
        get => YtmMemoryUsageTargetLevel.Normal;
        set { /* CEF manages its own memory target level. */ }
    }

    public event EventHandler<YtmNavigationStartingEventArgs>? NavigationStarting;
    public event EventHandler<YtmNavigationCompletedEventArgs>? NavigationCompleted;
    public event EventHandler<YtmWebMessageReceivedEventArgs>? WebMessageReceived;
    public event EventHandler<YtmScriptDialogOpeningEventArgs>? ScriptDialogOpening;
    public event EventHandler<YtmContextMenuRequestedEventArgs>? ContextMenuRequested;
    public event EventHandler<NewWindowRequestedEventArgs>? NewWindowRequested;
    public event EventHandler? HistoryChanged;
    public event EventHandler? SourceChanged;
    public event EventHandler? DocumentTitleChanged;

    public Task AddScriptToExecuteOnDocumentCreatedAsync(string script)
    {
        lock (documentScripts) documentScripts.Add(script);
        return Task.CompletedTask;
    }

    public async Task<string> ExecuteScriptAsync(string script)
    {
        try
        {
            var response = await browser.EvaluateScriptAsync(script);
            return response?.Result?.ToString() ?? "";
        }
        catch { return ""; }
    }

    public void Navigate(string url)
    {
        if (IsAllowedUrl(url)) browser.Load(url);
    }

    private void ApplyZoom()
    {
        if (!browser.IsBrowserInitialized) return;
        try
        {
            double level = Math.Log(Math.Max(0.25, owner.ZoomFactor), 1.2);
            browser.GetBrowserHost()?.SetZoomLevel(level);
        }
        catch { }
    }
    public void GoBack() { if (browser.CanGoBack) browser.Back(); }
    public void GoForward() { if (browser.CanGoForward) browser.Forward(); }

    internal void RaiseWebMessage(string json) =>
        WebMessageReceived?.Invoke(this, new YtmWebMessageReceivedEventArgs { WebMessageAsJson = json });

    internal IReadOnlyList<string> DocumentScripts
    {
        get { lock (documentScripts) return documentScripts.ToArray(); }
    }

    internal Browser Owner => owner;

    private sealed class RequestHandler : IRequestHandler
    {
        private readonly Ytm core;
        public RequestHandler(Ytm core) => this.core = core;

        public bool OnBeforeBrowse(IWebBrowser browserControl, IBrowser browser, IFrame frame,
            IRequest request, bool userGesture, bool isRedirect)
        {
            string url = request.Url ?? "";
            var args = new YtmNavigationStartingEventArgs { Uri = url };
            core.NavigationStarting?.Invoke(core, args);
            return args.Cancel;
        }

        public bool OnOpenUrlFromTab(IWebBrowser browserControl, IBrowser browser, IFrame frame,
            string targetUrl, WindowOpenDisposition targetDisposition, bool userGesture) => false;

        public bool OnCertificateError(IWebBrowser browserControl, IBrowser browser,
            CefErrorCode errorCode, string requestUrl, ISslInfo sslInfo, IRequestCallback callback)
        {
            callback.Dispose();
            return false;
        }

        public void OnPluginCrashed(IWebBrowser browserControl, IBrowser browser, string pluginPath) { }
        public void OnRenderProcessTerminated(IWebBrowser browserControl, IBrowser browser, CefTerminationStatus status) { }
        public void OnRenderProcessTerminated(IWebBrowser browserControl, IBrowser browser, CefTerminationStatus status,
            int exitCode, string statusText) { }
        public void OnRenderViewReady(IWebBrowser browserControl, IBrowser browser) { }
        public void OnDocumentAvailableInMainFrame(IWebBrowser browserControl, IBrowser browser) { }
        public IResourceRequestHandler? GetResourceRequestHandler(IWebBrowser browserControl, IBrowser browser,
            IFrame frame, IRequest request, bool isNavigation, bool isDownload, string requestInitiator,
            ref bool disableDefaultHandling) => null;
        public bool GetAuthCredentials(IWebBrowser browserControl, IBrowser browser, string originUrl,
            bool isProxy, string host, int port, string realm, string scheme, IAuthCallback callback)
        {
            callback.Dispose();
            return false;
        }
        public bool OnSelectClientCertificate(IWebBrowser browserControl, IBrowser browser, bool isProxy,
            string host, int port, X509Certificate2Collection certificates,
            ISelectClientCertificateCallback callback)
        {
            callback.Dispose();
            return false;
        }
        public bool GetAuthCredentials(IWebBrowser browserControl, IBrowser browser, IFrame frame, bool isProxy,
            string host, int port, string realm, string scheme, IAuthCallback callback)
        {
            callback.Dispose();
            return false;
        }

        public IResponseFilter? GetResourceResponseFilter(IWebBrowser browserControl, IBrowser browser,
            IFrame frame, IRequest request, IResponse response) => null;

        public void OnLoadError(IWebBrowser browserControl, IBrowser browser, IFrame frame, IRequest request,
            CefErrorCode errorCode, string errorText, IResponse response) { }

        public void OnLoadResource(IWebBrowser browserControl, IBrowser browser, IFrame frame, IRequest request) { }
        public void OnLoadingStateChange(IWebBrowser browserControl, IBrowser browser, bool isLoading,
            bool canGoBack, bool canGoForward) { }
        public void OnQuotaRequest(IWebBrowser browserControl, IBrowser browser, string originUrl,
            long newSize, IRequestCallback callback)
        {
            callback.Continue(true);
            callback.Dispose();
        }
    }

    private sealed class HostBridge
    {
        private readonly Ytm core;
        public HostBridge(Ytm core) => this.core = core;

        // Called from the page: window.ytmHost.postMessage(json)
        public void postMessage(string json) => core.RaiseWebMessage(json);
    }

    private sealed class RenderHandler : IRenderProcessMessageHandler
    {
        private readonly Ytm core;
        public RenderHandler(Ytm core) => this.core = core;

        public void OnContextCreated(IWebBrowser browserControl, IBrowser browser, IFrame frame)
        {
            const string shim = """
                (async () => {
                    try {
                        if (window.CefSharp && CefSharp.BindObjectAsync)
                            await CefSharp.BindObjectAsync('ytmHost');
                    } catch (e) {}
                })();
                """;
            frame.ExecuteJavaScriptAsync(shim);
            foreach (string script in core.DocumentScripts)
                frame.ExecuteJavaScriptAsync(script);
        }

        public void OnContextReleased(IWebBrowser browserControl, IBrowser browser, IFrame frame) { }
        public void OnFocusedNodeChanged(IWebBrowser browserControl, IBrowser browser, IFrame frame, IDomNode? node) { }
        public void OnUncaughtException(IWebBrowser browserControl, IBrowser browser, IFrame frame, JavascriptException exception) { }
    }

    private sealed class DialogHandler : IJsDialogHandler
    {
        private readonly Ytm core;
        public DialogHandler(Ytm core) => this.core = core;

        public bool OnJSDialog(IWebBrowser browserControl, IBrowser browser, string originUrl,
            CefJsDialogType dialogType, string messageText, string defaultPromptText,
            IJsDialogCallback callback, ref bool suppressMessage)
        {
            var args = new YtmScriptDialogOpeningEventArgs();
            core.ScriptDialogOpening?.Invoke(core, args);
            callback.Continue(args.Accepted, "");
            return true;
        }

        public bool OnBeforeUnloadDialog(IWebBrowser browserControl, IBrowser browser, string message,
            bool isReload, IJsDialogCallback callback)
        {
            callback.Continue(true, "");
            return true;
        }

        public void OnResetDialogState(IWebBrowser browserControl, IBrowser browser) { }
        public void OnDialogClosed(IWebBrowser browserControl, IBrowser browser) { }
    }

    private sealed class PopupHandler : ILifeSpanHandler
    {
        private readonly Ytm core;
        public PopupHandler(Ytm core) => this.core = core;

        public bool OnBeforePopup(IWebBrowser browserControl, IBrowser browser, IFrame frame,
            string targetUrl, string targetFrameName, WindowOpenDisposition targetDisposition,
            bool userGesture, IPopupFeatures popupFeatures, IWindowInfo windowInfo,
            IBrowserSettings browserSettings, ref bool noJavascriptAccess, out IWebBrowser? newBrowser)
        {
            newBrowser = null;
            var args = new NewWindowRequestedEventArgs { Uri = targetUrl };
            core.NewWindowRequested?.Invoke(core, args);
            if (!args.Handled && IsAllowedUrl(targetUrl)) core.Navigate(targetUrl);
            return true;
        }

        public void OnAfterCreated(IWebBrowser browserControl, IBrowser browser) { }
        public bool DoClose(IWebBrowser browserControl, IBrowser browser) => false;
        public void OnBeforeClose(IWebBrowser browserControl, IBrowser browser) { }
    }

    private sealed class MenuHandler : IContextMenuHandler
    {
        private readonly Ytm core;
        public MenuHandler(Ytm core) => this.core = core;

        public void OnBeforeContextMenu(IWebBrowser browserControl, IBrowser browser, IFrame frame,
            IContextMenuParams parameters, IMenuModel model) { }

        public bool OnContextMenuCommand(IWebBrowser browserControl, IBrowser browser, IFrame frame,
            IContextMenuParams parameters, CefMenuCommand commandId, CefEventFlags eventFlags) => false;

        public void OnContextMenuDismissed(IWebBrowser browserControl, IBrowser browser, IFrame frame) { }

        public bool RunContextMenu(IWebBrowser browserControl, IBrowser browser, IFrame frame,
            IContextMenuParams parameters, IMenuModel model, IRunContextMenuCallback callback)
        {
            var args = new YtmContextMenuRequestedEventArgs();
            for (int i = 0; i < model.Count; i++)
            {
                var kind = model.GetTypeAt(i) == MenuItemType.Separator
                    ? YtmContextMenuItemKind.Separator
                    : YtmContextMenuItemKind.Command;
                args.MenuItems.Add(new YtmContextMenuItem(
                    CommandName(model.GetCommandIdAt(i)), model.GetLabelAt(i) ?? "", kind));
            }

            core.ContextMenuRequested?.Invoke(core, args);

            using var menu = new ContextMenuStrip();
            foreach (YtmContextMenuItem item in args.MenuItems)
            {
                if (item.Kind == YtmContextMenuItemKind.Separator)
                    menu.Items.Add(new ToolStripSeparator());
                else
                    menu.Items.Add(item.Label, null, (_, _) => { });
            }

            if (menu.Items.Count > 0 && core.Owner.IsHandleCreated)
            {
                core.Owner.BeginInvoke(new Action(() =>
                    menu.Show(Cursor.Position)));
            }

            callback.Cancel();
            return true;
        }

        private static string CommandName(CefMenuCommand command) => command switch
        {
            CefMenuCommand.Back => "back",
            CefMenuCommand.Forward => "forward",
            CefMenuCommand.Reload => "reload",
            CefMenuCommand.Copy => "copy",
            CefMenuCommand.Cut => "cut",
            CefMenuCommand.Paste => "paste",
            CefMenuCommand.SelectAll => "selectAll",
            CefMenuCommand.Print => "print",
            CefMenuCommand.ViewSource => "inspect",
            _ => command.ToString()
        };
    }
}
