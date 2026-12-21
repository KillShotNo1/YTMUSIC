using System.Net.Http;
using System.Reflection;
using System.Threading;

namespace App;

internal sealed record UpdateInfo(bool Available, string LatestVersion, string Error);

/// <summary>
/// Checks the version.txt published in the GitHub repository once per app start. The result is
/// cached so the Settings window can show it immediately, and the manual button forces a new check.
/// </summary>
internal static class UpdateChecker
{
    internal const string ReleasesUrl = "https://github.com/KillShotNo1/YTMUSIC/releases";
    internal const string DirectDownloadUrl =
        "https://github.com/KillShotNo1/YTMUSIC/releases/latest/download/YouTubeMusic_Setup.exe";
    private const string VersionUrl = "https://raw.githubusercontent.com/KillShotNo1/YTMUSIC/main/version.txt";

    private static readonly HttpClient Client = new() { Timeout = TimeSpan.FromSeconds(8) };
    private static UpdateInfo? lastResult;
    private static int checking;

    static UpdateChecker()
    {
        Client.DefaultRequestHeaders.UserAgent.ParseAdd("YTMusic/" + CurrentVersion.ToString(3));
    }

    internal static event EventHandler? ResultChanged;

    internal static Version CurrentVersion =>
        Assembly.GetExecutingAssembly().GetName().Version ?? new Version(1, 0, 1);

    internal static UpdateInfo? LastResult => lastResult;

    internal static async Task<UpdateInfo> CheckAsync(bool force = false)
    {
        if (!force && lastResult != null) return lastResult;
        if (Interlocked.Exchange(ref checking, 1) == 1)
            return lastResult ?? new UpdateInfo(false, "", "Checking for updates...");

        UpdateInfo result;
        try
        {
            string text = await Client.GetStringAsync(VersionUrl).ConfigureAwait(false);
            string latestText = ParseVersion(text);
            if (!Version.TryParse(latestText, out Version? latest))
            {
                result = new UpdateInfo(false, "", "Update information is unavailable.");
            }
            else
            {
                result = new UpdateInfo(
                    latest.CompareTo(CurrentVersion) > 0,
                    latest.ToString(3),
                    "");
            }
        }
        catch
        {
            result = new UpdateInfo(false, "", "Could not reach GitHub.");
        }
        finally
        {
            Interlocked.Exchange(ref checking, 0);
        }

        lastResult = result;
        ResultChanged?.Invoke(null, EventArgs.Empty);
        return result;
    }

    // The published file is a single line like "1.0.2"; tolerate "v1.0.2", quotes and extra text.
    private static string ParseVersion(string raw)
    {
        string firstLine = (raw ?? "").Split(new[] { '\r', '\n' }, StringSplitOptions.RemoveEmptyEntries)
            .FirstOrDefault()?.Trim() ?? "";
        firstLine = firstLine.Trim('"', '\'', '`');
        if (firstLine.StartsWith("v", StringComparison.OrdinalIgnoreCase))
            firstLine = firstLine.Substring(1);
        return firstLine.Split(new[] { ' ', '\t' }, StringSplitOptions.RemoveEmptyEntries)
            .FirstOrDefault() ?? "";
    }
}
