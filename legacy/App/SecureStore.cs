using System.Security.Cryptography;
using System.Text;

namespace App;

/// <summary>
/// DPAPI-protected JSON settings stored as *.dat files in the app data folder.
/// Legacy plain *.json files are migrated on first load and then deleted.
/// </summary>
internal static class SecureStore
{
    private static readonly string Folder = Program.AppDataFolder;

    public static T? Load<T>(string name, Func<T?> fallback) where T : class
    {
        string path = Path.Combine(Folder, name + ".dat");
        string legacy = Path.Combine(Folder, name + ".json");

        try
        {
            if (File.Exists(path))
            {
                byte[] encrypted = File.ReadAllBytes(path);
                byte[] plain = ProtectedData.Unprotect(encrypted, null, DataProtectionScope.CurrentUser);
                T? value = Json.Deserialize<T>(Encoding.UTF8.GetString(plain));
                if (value != null) return value;
            }
        }
        catch { }

        // One-time migration from the old unencrypted JSON file.
        try
        {
            if (File.Exists(legacy))
            {
                T? value = Json.Deserialize<T>(File.ReadAllText(legacy));
                if (value != null)
                {
                    Save(name, value);
                    return value;
                }
            }
        }
        catch { }

        return fallback();
    }

    public static void Save<T>(string name, T value) where T : class
    {
        try
        {
            Directory.CreateDirectory(Folder);
            byte[] encrypted = ProtectedData.Protect(
                Encoding.UTF8.GetBytes(Json.Serialize(value)),
                null, DataProtectionScope.CurrentUser);

            string path = Path.Combine(Folder, name + ".dat");
            string tmp = path + ".tmp";
            File.WriteAllBytes(tmp, encrypted);

            if (File.Exists(path))
                File.SetAttributes(path, FileAttributes.Normal);
            Compat.MoveOverwrite(tmp, path);

            string legacy = Path.Combine(Folder, name + ".json");
            if (File.Exists(legacy)) File.Delete(legacy);
        }
        catch { }
    }
}
