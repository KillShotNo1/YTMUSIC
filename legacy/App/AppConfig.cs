namespace App;

/// <summary>Small persisted playback settings that are not hotkey-related.</summary>
internal sealed class AppConfig
{
    public static AppConfig Load() =>
        SecureStore.Load<AppConfig>("settings", () => null) ?? new AppConfig();

    /// <summary>Install new versions automatically on startup.</summary>
    public bool AutoUpdate { get; set; } = true;

    /// <summary>Last version an automatic update was attempted for (prevents retry loops).</summary>
    public string? LastUpdateAttempt { get; set; }

    /// <summary>Show the notification-area hint only the first time the app is sent there.</summary>
    public bool TrayHintShown { get; set; }

    public void Save() => SecureStore.Save("settings", this);
}
