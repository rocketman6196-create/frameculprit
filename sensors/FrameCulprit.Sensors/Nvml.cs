using System.Runtime.InteropServices;
using System.Text;

// Native libraries (nvml.dll is this assembly's only one) load from System32 only: the sidecar may run elevated,
// and the default search includes its own per-user install folder and PATH.
[assembly: DefaultDllImportSearchPaths(DllImportSearchPath.System32)]

namespace FrameCulprit.Sensors;

/// <summary>
/// The parts of NVIDIA's NVML (nvml.dll, installed with every NVIDIA driver) that tuning uses: power limit, clock
/// offsets and fan speed. Signatures are from NVIDIA's public nvml.h. Reads work for everyone; writes need an
/// administrator (NVML_ERROR_NO_PERMISSION otherwise).
/// </summary>
internal static class Nvml
{
    private const string Dll = "nvml.dll";

    public const int Success = 0;
    public const int NotSupported = 3;
    public const int NoPermission = 4;
    public const int GpuIsLost = 15;

    public const int ClockGraphics = 0;
    public const int ClockMem = 2;
    public const int PState0 = 0;
    public const uint FanPolicyManual = 1;

    /// <summary>nvmlClockOffset_v1: NVML_STRUCT_VERSION(ClockOffset, 1).</summary>
    [StructLayout(LayoutKind.Sequential)]
    public struct ClockOffset
    {
        public uint Version;
        public int Type;
        public int PState;
        public int ClockOffsetMhz;
        public int MinClockOffsetMhz;
        public int MaxClockOffsetMhz;

        public static ClockOffset For(int type) =>
            new() { Version = StructVersion<ClockOffset>(1), Type = type, PState = PState0 };
    }

    /// <summary>nvmlFanSpeedInfo_v1.</summary>
    [StructLayout(LayoutKind.Sequential)]
    public struct FanSpeedInfo
    {
        public uint Version;
        public uint Fan;
        public uint Speed;

        public static FanSpeedInfo For(uint fan) => new() { Version = StructVersion<FanSpeedInfo>(1), Fan = fan };
    }

    /// <summary>NVML's versioned structs carry their size and version: sizeof | version &lt;&lt; 24.</summary>
    internal static uint StructVersion<T>(uint version) where T : struct => (uint)Marshal.SizeOf<T>() | (version << 24);

    [DllImport(Dll, EntryPoint = "nvmlInit_v2")]
    public static extern int Init();

    [DllImport(Dll, EntryPoint = "nvmlShutdown")]
    public static extern int Shutdown();

    [DllImport(Dll, EntryPoint = "nvmlErrorString")]
    private static extern IntPtr ErrorStringPtr(int result);

    [DllImport(Dll, EntryPoint = "nvmlDeviceGetCount_v2")]
    public static extern int DeviceGetCount(out uint count);

    [DllImport(Dll, EntryPoint = "nvmlDeviceGetHandleByIndex_v2")]
    public static extern int DeviceGetHandleByIndex(uint index, out IntPtr device);

    [DllImport(Dll, EntryPoint = "nvmlDeviceGetName")]
    private static extern int DeviceGetName(IntPtr device, byte[] name, uint length);

    [DllImport(Dll, EntryPoint = "nvmlDeviceGetPowerManagementLimitConstraints")]
    public static extern int DeviceGetPowerManagementLimitConstraints(IntPtr device, out uint minMw, out uint maxMw);

    [DllImport(Dll, EntryPoint = "nvmlDeviceGetPowerManagementDefaultLimit")]
    public static extern int DeviceGetPowerManagementDefaultLimit(IntPtr device, out uint mw);

    [DllImport(Dll, EntryPoint = "nvmlDeviceGetPowerManagementLimit")]
    public static extern int DeviceGetPowerManagementLimit(IntPtr device, out uint mw);

    [DllImport(Dll, EntryPoint = "nvmlDeviceSetPowerManagementLimit")]
    public static extern int DeviceSetPowerManagementLimit(IntPtr device, uint mw);

    [DllImport(Dll, EntryPoint = "nvmlDeviceGetClockOffsets")]
    public static extern int DeviceGetClockOffsets(IntPtr device, ref ClockOffset info);

    [DllImport(Dll, EntryPoint = "nvmlDeviceSetClockOffsets")]
    public static extern int DeviceSetClockOffsets(IntPtr device, ref ClockOffset info);

    [DllImport(Dll, EntryPoint = "nvmlDeviceGetNumFans")]
    public static extern int DeviceGetNumFans(IntPtr device, out uint count);

    [DllImport(Dll, EntryPoint = "nvmlDeviceGetMinMaxFanSpeed")]
    public static extern int DeviceGetMinMaxFanSpeed(IntPtr device, out uint min, out uint max);

    [DllImport(Dll, EntryPoint = "nvmlDeviceGetFanSpeed_v2")]
    public static extern int DeviceGetFanSpeed(IntPtr device, uint fan, out uint pct);

    [DllImport(Dll, EntryPoint = "nvmlDeviceGetFanSpeedRPM")]
    public static extern int DeviceGetFanSpeedRpm(IntPtr device, ref FanSpeedInfo info);

    [DllImport(Dll, EntryPoint = "nvmlDeviceGetFanControlPolicy_v2")]
    public static extern int DeviceGetFanControlPolicy(IntPtr device, uint fan, out uint policy);

    [DllImport(Dll, EntryPoint = "nvmlDeviceSetFanSpeed_v2")]
    public static extern int DeviceSetFanSpeed(IntPtr device, uint fan, uint pct);

    [DllImport(Dll, EntryPoint = "nvmlDeviceSetDefaultFanSpeed_v2")]
    public static extern int DeviceSetDefaultFanSpeed(IntPtr device, uint fan);

    public static string DeviceName(IntPtr device)
    {
        byte[] buffer = new byte[96];
        if (DeviceGetName(device, buffer, (uint)buffer.Length) != Success)
            return "NVIDIA graphics card";
        int end = Array.IndexOf(buffer, (byte)0);
        return Encoding.UTF8.GetString(buffer, 0, end < 0 ? buffer.Length : end);
    }

    /// <summary>Plain English for an NVML result.</summary>
    public static string Describe(int result) => result switch
    {
        NoPermission => "needs FrameCulprit to run as administrator",
        NotSupported => "isn't supported by this card or driver",
        GpuIsLost => "the graphics card stopped responding",
        _ => Marshal.PtrToStringAnsi(ErrorStringPtr(result)) ?? $"NVML error {result}",
    };
}
