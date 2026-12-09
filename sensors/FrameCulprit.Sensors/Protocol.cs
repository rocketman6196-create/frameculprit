using System.Text.Json;
using System.Text.Json.Serialization;

namespace FrameCulprit.Sensors;

// Wire protocol: one JSON object per line on stdout (NDJSON).
// Must stay in sync with src-tauri/crates/core/src/protocol.rs.

[JsonPolymorphic(TypeDiscriminatorPropertyName = "type")]
[JsonDerivedType(typeof(HelloMessage), "hello")]
[JsonDerivedType(typeof(InventoryMessage), "inventory")]
[JsonDerivedType(typeof(SampleMessage), "sample")]
[JsonDerivedType(typeof(LogMessage), "log")]
[JsonDerivedType(typeof(TuningCapsMessage), "tuningCaps")]
internal abstract record Message;

internal sealed record HelloMessage(
    int Protocol,
    bool IsAdmin,
    bool PawnIoInstalled,
    string? PawnIoVersion,
    bool DriverEnabled) : Message;

internal sealed record InventoryMessage(
    CpuInventory? Cpu,
    IReadOnlyList<GpuInventory> Gpus,
    MemoryInventory? Memory) : Message;

internal sealed record SampleMessage(
    double TMs,
    CpuSample? Cpu,
    IReadOnlyList<GpuSample> Gpus,
    TuningSample? Tuning) : Message;

internal sealed record LogMessage(string Level, string Message) : Message;

/// <summary>What tuning can control; sent after tuning is turned on.</summary>
internal sealed record TuningCapsMessage(
    IReadOnlyList<NvGpuCaps> Gpus,
    IReadOnlyList<FanInfo> Fans,
    string? Message) : Message;

internal sealed record NvGpuCaps(
    int Index,
    string Name,
    int PowerMinW,
    int PowerMaxW,
    int PowerDefaultW,
    bool Offsets,
    int CoreMinMhz,
    int CoreMaxMhz,
    int MemMinMhz,
    int MemMaxMhz);

/// <summary>Group is "gpu", "motherboard" or "other".</summary>
internal sealed record FanInfo(string Id, string Name, string Group, int MinPct, int MaxPct);

internal sealed record TuningSample(
    IReadOnlyList<NvGpuState> Gpus,
    IReadOnlyList<FanState> Fans,
    bool DriverReset,
    bool Watchdog,
    string? Error);

internal sealed record NvGpuState(int Index, int? PowerLimitW, int CoreOffsetMhz, int MemOffsetMhz, long Seq);

internal sealed record FanState(string Id, int? Rpm, int? Pct, bool Controlled);

// Commands: one JSON object per stdin line (see `Command` in protocol.rs).

[JsonPolymorphic(TypeDiscriminatorPropertyName = "cmd")]
[JsonDerivedType(typeof(TuningCommand), "tuning")]
[JsonDerivedType(typeof(ApplyCommand), "apply")]
[JsonDerivedType(typeof(ResetCommand), "reset")]
internal abstract record Command;

internal sealed record TuningCommand(bool Enabled, bool Fans) : Command;

/// <summary>The whole wanted state, every second; also the heartbeat. Fans left out go back to Auto.</summary>
internal sealed record ApplyCommand(GpuApply? Gpu, IReadOnlyList<FanApply>? Fans) : Command;

internal sealed record ResetCommand(bool All) : Command;

internal sealed record GpuApply(int Index, long Seq, int? PowerLimitW, int CoreOffsetMhz, int MemOffsetMhz);

/// <summary>A null Pct hands the fan back to the motherboard or driver.</summary>
internal sealed record FanApply(string Id, int? Pct);

internal sealed record CpuInventory(string Name);

internal sealed record GpuInventory(string Id, string Name, string Vendor);

internal sealed record MemoryInventory(
    string? Type,
    int? SpeedMts,
    int Modules,
    int TotalMb,
    string? ChannelMode,
    bool ChannelModeInferred);

internal sealed record CpuSample(
    float? TempC,
    float? TjMaxC,
    float? PackagePowerW);

internal sealed record GpuSample(
    string Id,
    float? TempC,
    float? HotspotC,
    float? LoadPct,
    float? VramUsedMb,
    float? VramTotalMb,
    float? ClockMhz,
    float? PowerW);

[JsonSourceGenerationOptions(
    PropertyNamingPolicy = JsonKnownNamingPolicy.CamelCase,
    DefaultIgnoreCondition = JsonIgnoreCondition.Never,
    WriteIndented = false)]
[JsonSerializable(typeof(Message))]
[JsonSerializable(typeof(Command))]
internal sealed partial class ProtocolJson : JsonSerializerContext;

internal static class Wire
{
    public const int ProtocolVersion = 2;

    private static readonly object Gate = new();
    private static readonly Stream Stdout = Console.OpenStandardOutput();
    private static readonly byte[] NewLine = "\n"u8.ToArray();

    /// <summary>One message as the line the app reads.</summary>
    public static string Serialize(Message message) => JsonSerializer.Serialize(message, ProtocolJson.Default.Message);

    public static void Send(Message message)
    {
        byte[] bytes = JsonSerializer.SerializeToUtf8Bytes(message, ProtocolJson.Default.Message);
        lock (Gate)
        {
            Stdout.Write(bytes);
            Stdout.Write(NewLine);
            Stdout.Flush();
        }
    }

    public static void Log(string level, string text) => Send(new LogMessage(level, text));

    /// <summary>Parses one stdin line; null for blank lines and commands this version doesn't know.</summary>
    public static Command? ParseCommand(string line)
    {
        if (string.IsNullOrWhiteSpace(line))
            return null;
        try
        {
            return JsonSerializer.Deserialize(line, ProtocolJson.Default.Command);
        }
        catch (Exception ex) when (ex is JsonException or NotSupportedException)
        {
            return null;
        }
    }
}
