using System.Diagnostics;
using System.Net.Http;
using System.Net.Http.Headers;

namespace App;

/// <summary>
/// Downloads the installer published as a GitHub release asset and runs it silently.
/// The installer performs the actual update and restarts the app when it is done.
/// </summary>
internal static class AutoUpdater
{
    private const string ReleaseApiUrl = "https://api.github.com/repos/KillShotNo1/YTMUSIC/releases/latest";
    private const string AssetName = "YouTubeMusic_Setup.exe";

    private static readonly HttpClient Client = new() { Timeout = TimeSpan.FromMinutes(10) };

    static AutoUpdater()
    {
        Client.DefaultRequestHeaders.UserAgent.ParseAdd("YTMusic/" + UpdateChecker.CurrentVersion.ToString(3));
        Client.DefaultRequestHeaders.Accept.Add(new MediaTypeWithQualityHeaderValue("application/vnd.github+json"));
    }

    /// <summary>
    /// Starts the silent update. Returns true only after the installer process has been launched;
    /// the caller should then exit so the installer can replace the running files.
    /// </summary>
    internal static async Task<bool> StartAsync(string latestVersion)
    {
        try
        {
            string json = await Client.GetStringAsync(ReleaseApiUrl).ConfigureAwait(false);
            Dictionary<string, object>? release = Json.Object(json);
            if (release == null ||
                !release.TryGetValue("assets", out object? assetsValue) ||
                !(assetsValue is object[] assets))
                return false;

            string? downloadUrl = null;
            foreach (object assetValue in assets)
            {
                if (!(assetValue is Dictionary<string, object> asset)) continue;
                string? url = Json.String(asset, "browser_download_url");
                if (url != null && url.EndsWith(AssetName, StringComparison.OrdinalIgnoreCase))
                {
                    downloadUrl = url;
                    break;
                }
            }
            if (string.IsNullOrWhiteSpace(downloadUrl)) return false;

            string updateDir = Path.Combine(Program.AppDataFolder, "Update");
            Directory.CreateDirectory(updateDir);
            string setupPath = Path.Combine(updateDir, AssetName);

            string? tempPath = null;
            try
            {
                tempPath = setupPath + ".downloading";
                if (File.Exists(tempPath)) File.Delete(tempPath);

                using (var response = await Client.GetAsync(downloadUrl, HttpCompletionOption.ResponseHeadersRead).ConfigureAwait(false))
                {
                    response.EnsureSuccessStatusCode();
                    using var file = new FileStream(tempPath, FileMode.Create, FileAccess.Write, FileShare.None, 81920, useAsync: true);
                    await response.Content.CopyToAsync(file).ConfigureAwait(false);
                }

                if (new FileInfo(tempPath).Length < 1_000_000) return false;

                if (File.Exists(setupPath)) File.Delete(setupPath);
                File.Move(tempPath, setupPath);
                tempPath = null;
            }
            finally
            {
                if (tempPath != null && File.Exists(tempPath))
                {
                    try { File.Delete(tempPath); } catch { }
                }
            }

            // Never run an older setup just because version.txt was bumped before the release asset.
            if (Version.TryParse(latestVersion, out Version? expected) &&
                !DownloadedSetupIsCurrent(setupPath, Normalize(expected)))
            {
                try { File.Delete(setupPath); } catch { }
                return false;
            }

            var start = new ProcessStartInfo(setupPath, "/silent")
            {
                UseShellExecute = true,
                WorkingDirectory = updateDir
            };
            Process.Start(start);
            return true;
        }
        catch
        {
            return false;
        }
    }

    private static bool DownloadedSetupIsCurrent(string setupPath, Version expected)
    {
        try
        {
            string? product = FileVersionInfo.GetVersionInfo(setupPath).ProductVersion;
            string first = (product ?? "").Split('+', '-')[0].Trim().TrimStart('v', 'V');
            if (!Version.TryParse(first, out Version? actual)) return true; // unknown: let setup decide
            return Normalize(actual) >= expected;
        }
        catch
        {
            return true;
        }
    }

    private static Version Normalize(Version version) =>
        new(version.Major, version.Minor, Math.Max(version.Build, 0));
}
