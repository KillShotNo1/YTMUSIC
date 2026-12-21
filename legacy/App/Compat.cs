namespace App;

/// <summary>.NET Framework 4.8 shims for a few newer BCL helpers.</summary>
internal static class Compat
{
    public static double Clamp(double value, double min, double max) =>
        value < min ? min : value > max ? max : value;

    public static bool IsFinite(double value) =>
        !double.IsNaN(value) && !double.IsInfinity(value);

    public static void MoveOverwrite(string source, string destination)
    {
        if (File.Exists(destination)) File.Delete(destination);
        File.Move(source, destination);
    }
}
