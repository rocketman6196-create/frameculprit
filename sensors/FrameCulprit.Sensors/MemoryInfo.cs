using System.Text.RegularExpressions;

namespace FrameCulprit.Sensors;

/// <summary>A memory module as reported by SMBIOS, decoupled from LibreHardwareMonitor for testing.</summary>
internal readonly record struct Module(string? Type, int SizeMb, int SpeedMts, string? BankLocator, string? DeviceLocator);

internal static partial class MemoryInfo
{
    public static MemoryInventory? Summarize(IReadOnlyList<Module> all)
    {
        List<Module> modules = all.Where(m => m.SizeMb > 0).ToList();
        if (modules.Count == 0)
            return null;

        string? type = modules.Select(m => m.Type).FirstOrDefault(t => t is not null);
        int speed = modules.Select(m => m.SpeedMts).Where(s => s > 0).DefaultIfEmpty(0).Min();

        (string? mode, bool inferred) = ChannelMode(modules);

        return new MemoryInventory(
            Type: type,
            SpeedMts: speed > 0 ? speed : null,
            Modules: modules.Count,
            TotalMb: modules.Sum(m => m.SizeMb),
            ChannelMode: mode,
            ChannelModeInferred: inferred);
    }

    /// <summary>
    /// Windows has no API for the active channel mode. Board vendors usually encode the channel in the
    /// SMBIOS locator strings ("CHANNEL A", "ChannelB-DIMM1"); when they don't, we fall back to the module count.
    /// </summary>
    internal static (string? Mode, bool Inferred) ChannelMode(IReadOnlyList<Module> modules)
    {
        HashSet<string> channels = [];
        foreach (Module m in modules)
        {
            string text = $"{m.BankLocator} {m.DeviceLocator}";
            Match match = ChannelPattern().Match(text);
            if (match.Success)
                channels.Add(match.Groups[1].Value.ToUpperInvariant());
        }

        if (channels.Count > 0)
            return (Name(channels.Count), false);

        return modules.Count switch
        {
            1 => ("Single-channel", false),
            2 or 4 => ("Dual-channel", true),
            _ => (null, true),
        };
    }

    private static string Name(int channels) => channels switch
    {
        1 => "Single-channel",
        2 => "Dual-channel",
        3 => "Triple-channel",
        4 => "Quad-channel",
        _ => $"{channels}-channel",
    };

    public static string? TypeName(string memoryType) => memoryType switch
    {
        "DDR3" or "DDR4" or "DDR5" or "LPDDR3" or "LPDDR4" or "LPDDR5" => memoryType,
        "DDR2" or "DDR2_FBDIMM" => "DDR2",
        _ => null,
    };

    // Matches "CHANNEL A", "ChannelB-DIMM1", "CH A"; the lookahead stops "CHANNEL" itself matching as "CH" + "A".
    [GeneratedRegex(@"(?:CHANNEL\s*-?\s*|\bCH\s*)([A-H])(?![A-Z])", RegexOptions.IgnoreCase)]
    private static partial Regex ChannelPattern();
}
