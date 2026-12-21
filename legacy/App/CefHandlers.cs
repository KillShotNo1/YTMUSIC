using CefSharp;
using CefSharp.Handler;

namespace App;

/// <summary>Accepts JavaScript dialogs instead of showing "leave site?" prompts.</summary>
internal sealed class YtmDialogHandler : JsDialogHandler
{
    protected override bool OnJSDialog(IWebBrowser browserControl, IBrowser browser,
        string originUrl, CefJsDialogType dialogType, string messageText, string defaultPromptText,
        IJsDialogCallback callback, ref bool suppressMessage)
    {
        callback.Continue(true, "");
        return true;
    }

    protected override bool OnBeforeUnloadDialog(IWebBrowser browserControl, IBrowser browser,
        string messageText, bool isReload, IJsDialogCallback callback)
    {
        callback.Continue(true, "");
        return true;
    }
}

/// <summary>Removes browser-only actions; this menu belongs to a music player, not a browser.</summary>
internal sealed class YtmMenuHandler : ContextMenuHandler
{
    private static readonly CefMenuCommand[] Blocked =
    {
        CefMenuCommand.Back, CefMenuCommand.Forward, CefMenuCommand.Reload,
        CefMenuCommand.ReloadNoCache, CefMenuCommand.StopLoad,
        CefMenuCommand.Print, CefMenuCommand.ViewSource, CefMenuCommand.Find
    };

    protected override void OnBeforeContextMenu(IWebBrowser browserControl, IBrowser browser,
        IFrame frame, IContextMenuParams parameters, IMenuModel model)
    {
        foreach (CefMenuCommand command in Blocked)
        {
            model.Remove(command);
        }
        base.OnBeforeContextMenu(browserControl, browser, frame, parameters, model);
    }
}
