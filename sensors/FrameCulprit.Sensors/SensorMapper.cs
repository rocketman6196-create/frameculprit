namespace FrameCulprit.Sensors;

/// <summary>A flattened LibreHardwareMonitor sensor reading, decoupled from the library so it can be tested.</summary>
internal readonly record struct Reading(string Type, string Name, float? Value);

/// <summary>
/// Picks the sensors FrameCulprit shows out of LibreHardwareMonitor's sensor tree.
/// Sensor names differ between vendors and library versions, so each metric has an ordered list of candidates.
/// </summary>
internal static class SensorMapper
{
    private static readonly string[] CpuTempNames =
        ["CPU Package", "Core (Tctl/Tdie)", "Core (Tdie)", "Core (Tctl)", "Core Max", "Core Average"];

    private static readonly string[] CpuPowerNames = ["CPU Package", "Package"];

    private static readonly string[] GpuPowerNames = ["GPU Package", "GPU PPT", "GPU Power", "GPU Core"];

    public static CpuSample MapCpu(IReadOnlyList<Reading> readings)
    {
        return new CpuSample(
            TempC: First(readings, "Temperature", CpuTempNames),
            TjMaxC: TjMax(readings),
            PackagePowerW: First(readings, "Power", CpuPowerNames));
    }

    public static GpuSample MapGpu(string id, IReadOnlyList<Reading> readings)
    {
        return new GpuSample(
            Id: id,
            TempC: First(readings, "Temperature", ["GPU Core"]),
            HotspotC: First(readings, "Temperature", ["GPU Hot Spot"]),
            LoadPct: First(readings, "Load", ["GPU Core", "D3D 3D"]),
            VramUsedMb: Megabytes(readings, ["GPU Memory Used", "D3D Dedicated Memory Used"]),
            VramTotalMb: Megabytes(readings, ["GPU Memory Total", "D3D Dedicated Memory Total"]),
            ClockMhz: First(readings, "Clock", ["GPU Core"]),
            PowerW: First(readings, "Power", GpuPowerNames));
    }

    /// <summary>Intel exposes "Core #n" plus "Core #n Distance to TjMax"; their sum is the throttle point.</summary>
    internal static float? TjMax(IReadOnlyList<Reading> readings)
    {
        foreach (Reading distance in readings)
        {
            if (distance.Type != "Temperature" || distance.Value is not { } d)
                continue;

            const string suffix = " Distance to TjMax";
            if (!distance.Name.EndsWith(suffix, StringComparison.Ordinal))
                continue;

            string coreName = distance.Name[..^suffix.Length];
            foreach (Reading core in readings)
            {
                if (core.Type == "Temperature" && core.Name == coreName && core.Value is { } t)
                    return MathF.Round(t + d);
            }
        }

        return null;
    }

    /// <summary>VRAM is "SmallData" (MB) in older library versions and "Data" (GB) in newer ones.</summary>
    private static float? Megabytes(IReadOnlyList<Reading> readings, string[] names)
    {
        if (First(readings, "SmallData", names) is { } mb)
            return mb;
        if (First(readings, "Data", names) is { } gb)
            return gb * 1024f;
        return null;
    }

    private static float? First(IReadOnlyList<Reading> readings, string type, string[] names)
    {
        foreach (string name in names)
        {
            foreach (Reading r in readings)
            {
                if (r.Type == type && r.Name == name && r.Value is { } v && float.IsFinite(v))
                    return v;
            }
        }

        return null;
    }
}
