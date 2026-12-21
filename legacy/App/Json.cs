using System.Globalization;
using System.Web.Script.Serialization;

namespace App;

/// <summary>
/// Thin wrapper around the JSON serializer built into .NET Framework.
/// Removes the need to ship System.Text.Json and its dependencies.
/// </summary>
internal static class Json
{
    private static readonly JavaScriptSerializer Serializer = new JavaScriptSerializer
    {
        MaxJsonLength = int.MaxValue
    };

    public static string Serialize<T>(T value) => Serializer.Serialize(value);

    public static T? Deserialize<T>(string json) => Serializer.Deserialize<T>(json);

    public static Dictionary<string, object>? Object(string json)
    {
        try { return Serializer.Deserialize<Dictionary<string, object>>(json); }
        catch { return null; }
    }

    public static string? String(Dictionary<string, object>? obj, string name) =>
        obj != null && obj.TryGetValue(name, out object? value) && value is string text ? text : null;

    public static bool Bool(Dictionary<string, object>? obj, string name) =>
        obj != null && obj.TryGetValue(name, out object? value) && value is bool flag && flag;

    public static double Number(Dictionary<string, object>? obj, string name)
    {
        if (obj == null || !obj.TryGetValue(name, out object? value) || value == null) return 0;
        try { return Convert.ToDouble(value, CultureInfo.InvariantCulture); }
        catch { return 0; }
    }
}
