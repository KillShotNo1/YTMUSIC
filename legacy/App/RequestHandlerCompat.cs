using CefSharp;
using CefSharp.Handler;

namespace App;

/// <summary>Keeps the CEF browser on YouTube Music and its Google support domains.</summary>
internal sealed class YtmRequestHandler : RequestHandler
{
    private static readonly string[] AllowedHostSuffixes =
    {
        "youtube.com", "google.com", "googleusercontent.com", "googleapis.com",
        "gstatic.com", "ytimg.com", "doubleclick.net", "googlesyndication.com",
        "googleadservices.com"
    };

    protected override bool OnBeforeBrowse(IWebBrowser browserControl, IBrowser browser, IFrame frame,
        IRequest request, bool userGesture, bool isRedirect)
    {
        string url = request.Url ?? "";
        if (!IsAllowedUrl(url)) return true;
        return base.OnBeforeBrowse(browserControl, browser, frame, request, userGesture, isRedirect);
    }

    private static bool IsAllowedUrl(string url)
    {
        if (!Uri.TryCreate(url, UriKind.Absolute, out Uri? uri)) return false;
        string host = uri.Host.ToLowerInvariant();
        foreach (string suffix in AllowedHostSuffixes)
            if (host == suffix || host.EndsWith("." + suffix, StringComparison.Ordinal)) return true;
        return false;
    }
}
