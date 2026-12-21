namespace App;

internal sealed class HotkeyConfig
{
    public uint PlayPauseMod { get; set; } = 0x0001;           // Alt
    public uint PlayPauseVk { get; set; } = 0x20;              // Space
    public uint NextMod { get; set; } = 0x0001;                // Alt
    public uint NextVk { get; set; } = 0x45;                   // E
    public uint PrevMod { get; set; } = 0x0001;                // Alt
    public uint PrevVk { get; set; } = 0x51;                   // Q
    public uint MuteMod { get; set; } = 0x0001;                // Alt
    public uint MuteVk { get; set; } = 0x4D;                   // M

    public static HotkeyConfig Load() =>
        SecureStore.Load<HotkeyConfig>("hotkeys", () => null) ?? new HotkeyConfig();

    public void Save() => SecureStore.Save("hotkeys", this);
}
