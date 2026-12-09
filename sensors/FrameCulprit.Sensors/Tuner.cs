using System.Diagnostics;
using LibreHardwareMonitor.Hardware;

namespace FrameCulprit.Sensors;

/// <summary>
/// Writes tuning to the hardware: NVIDIA cards through NVML (power limit, clock offsets, fans) and every other fan
/// through LibreHardwareMonitor's controls (motherboard headers need PawnIO; AMD cards' fans). FrameCulprit decides
/// what to write; this class only writes it, and puts back everything it changed when FrameCulprit closes, crashes
/// or stops sending commands for <see cref="WatchdogMs"/>.
///
/// Not thread-safe: callers hold one lock around every call and around LibreHardwareMonitor's updates.
/// </summary>
internal sealed class Tuner(Computer computer, bool driverEnabled)
{
    /// <summary>FrameCulprit sends the wanted state every second; this long without it and everything goes back.</summary>
    public const long WatchdogMs = 10_000;

    private readonly Stopwatch _clock = Stopwatch.StartNew();
    private readonly List<NvGpu> _gpus = [];
    private readonly List<BoardFan> _boardFans = [];
    private bool _nvml;
    /// <summary>Samples until LibreHardwareMonitor's report is logged, when FRAMECULPRIT_LHM_REPORT is set.</summary>
    private int _reportIn = -1;
    private long _lastCommandMs;
    private bool _driverReset;
    private bool _watchdog;
    private string? _error;
    private string? _lastLogged;

    public bool Enabled { get; private set; }

    public void Handle(Command command)
    {
        _lastCommandMs = _clock.ElapsedMilliseconds;
        switch (command)
        {
            case TuningCommand t when t.Enabled:
                Enable(t.Fans);
                break;
            case TuningCommand:
                Disable();
                break;
            case ApplyCommand a when Enabled:
                Apply(a);
                break;
            case ResetCommand r when Enabled:
                Reset(r.All);
                break;
        }
    }

    private void Enable(bool fans)
    {
        if (!Enabled)
        {
            Enabled = true;
            StartNvml();
        }

        string? message = null;
        if (fans && driverEnabled && !computer.IsMotherboardEnabled)
        {
            computer.IsMotherboardEnabled = true;
            foreach (IHardware hw in computer.Hardware)
                Program.DisableHistory(hw);
        }
        else if (fans && !driverEnabled)
        {
            message = "Case and CPU fans need PawnIO and FrameCulprit running as administrator.";
        }

        ScanBoardFans();
        if (Environment.GetEnvironmentVariable("FRAMECULPRIT_LHM_REPORT") is { Length: > 0 })
            _reportIn = 3;
        if (_boardFans.Count == 0 && fans && driverEnabled)
            message = "No motherboard fan controller LibreHardwareMonitor can drive was found. Some boards only allow fan control in the BIOS.";

        Wire.Send(new TuningCapsMessage(
            _gpus.Select(g => g.Caps).ToList(),
            _gpus.Where(g => g.FanCount > 0).Select(g => new FanInfo(g.FanId, $"{g.Name} fans", "gpu", g.FanMin, g.FanMax))
                .Concat(_boardFans.Select(f => new FanInfo(f.Id, f.Name, f.Group, f.Min, f.Max)))
                .ToList(),
            message));
    }

    private void Disable()
    {
        if (!Enabled)
            return;
        Reset(all: false);
        Enabled = false;
        _gpus.Clear();
        _boardFans.Clear();
        if (_nvml)
        {
            Nvml.Shutdown();
            _nvml = false;
        }
    }

    private void StartNvml()
    {
        _gpus.Clear();
        try
        {
            if (Nvml.Init() != Nvml.Success)
                return;
            _nvml = true;
            if (Nvml.DeviceGetCount(out uint count) != Nvml.Success)
                return;
            for (uint i = 0; i < count; i++)
            {
                if (Nvml.DeviceGetHandleByIndex(i, out IntPtr handle) == Nvml.Success)
                    _gpus.Add(new NvGpu((int)i, handle));
            }
        }
        catch (Exception ex) when (ex is DllNotFoundException or EntryPointNotFoundException)
        {
            // No NVIDIA driver (or a very old one): nothing to tune through NVML.
        }
    }

    private void ScanBoardFans()
    {
        // Controls already driven keep their state: a rescan only adds new ones.
        Dictionary<string, BoardFan> known = _boardFans.ToDictionary(f => f.Id);
        _boardFans.Clear();
        foreach (IHardware hw in computer.Hardware)
        {
            Scan(hw);
            foreach (IHardware sub in hw.SubHardware)
                Scan(sub);
        }

        void Scan(IHardware hw)
        {
            // NVIDIA cards' fans go through NVML, NVIDIA's documented interface.
            if (hw.HardwareType == HardwareType.GpuNvidia)
                return;
            foreach (ISensor s in hw.Sensors)
            {
                if (s.SensorType != SensorType.Control || s.Control is not { } control)
                    continue;
                string id = s.Identifier.ToString();
                if (known.TryGetValue(id, out BoardFan? existing))
                {
                    _boardFans.Add(existing);
                    continue;
                }
                ISensor? rpm = hw.Sensors.FirstOrDefault(f => f.SensorType == SensorType.Fan && f.Index == s.Index);
                _boardFans.Add(new BoardFan(id, FanName(rpm?.Name, s.Name), GroupOf(hw.HardwareType.ToString()), control, s, rpm));
            }
        }
    }

    private void Apply(ApplyCommand command)
    {
        if (command.Gpu is { } want)
        {
            NvGpu? gpu = _gpus.FirstOrDefault(g => g.Index == want.Index);
            // Only a new seq is written, so a card whose driver reset its settings isn't tuned again behind
            // FrameCulprit's back.
            if (gpu is not null && gpu.Seq != want.Seq)
            {
                gpu.Seq = want.Seq;
                ApplyGpu(gpu, want);
            }
        }

        Dictionary<string, int?> fans = (command.Fans ?? []).GroupBy(f => f.Id).ToDictionary(g => g.Key, g => g.First().Pct);
        foreach (NvGpu gpu in _gpus.Where(g => g.FanCount > 0))
            SetGpuFans(gpu, fans.GetValueOrDefault(gpu.FanId));
        foreach (BoardFan fan in _boardFans)
            SetBoardFan(fan, fans.GetValueOrDefault(fan.Id));
    }

    private void ApplyGpu(NvGpu gpu, GpuApply want)
    {
        if (want.PowerLimitW is not null || gpu.PowerTouched)
        {
            uint? mw = want.PowerLimitW is { } watts
                ? ClampPowerMw(watts, gpu.PowerMinMw, gpu.PowerMaxMw)
                : gpu.PowerDefaultMw;
            if (mw is not { } limit)
            {
                Error("The graphics card didn't report a power limit range that makes sense, so its power limit was left alone.");
            }
            else
            {
                int r = Nvml.DeviceSetPowerManagementLimit(gpu.Handle, limit);
                if (r == Nvml.Success)
                    gpu.PowerTouched = want.PowerLimitW is not null;
                else
                    Fail("Setting the power limit", r);
            }
        }

        if (gpu.Offsets)
        {
            if (want.CoreOffsetMhz != 0 || gpu.CoreTouched)
                gpu.CoreTouched = SetOffset(gpu, Nvml.ClockGraphics, want.CoreOffsetMhz, gpu.CoreRange, gpu.CoreTouched);
            if (want.MemOffsetMhz != 0 || gpu.MemTouched)
                gpu.MemTouched = SetOffset(gpu, Nvml.ClockMem, want.MemOffsetMhz, gpu.MemRange, gpu.MemTouched);
        }

        // What the driver reports after the write is what later reads must match; a driver reset puts it back
        // to stock.
        gpu.Expected = gpu.Read();
    }

    /// <summary>Returns whether the offset is now FrameCulprit's (non-zero).</summary>
    private bool SetOffset(NvGpu gpu, int type, int mhz, (int Min, int Max) range, bool touched)
    {
        string what = type == Nvml.ClockGraphics ? "core" : "memory";
        // Zero is stock and always allowed. Anything else must fit a range that makes sense.
        if (mhz != 0 && range.Min > range.Max)
        {
            Error($"The graphics card didn't report a {what} clock range that makes sense, so that offset was left alone.");
            return touched;
        }
        Nvml.ClockOffset info = Nvml.ClockOffset.For(type);
        info.ClockOffsetMhz = mhz == 0 ? 0 : Math.Clamp(mhz, range.Min, range.Max);
        int r = Nvml.DeviceSetClockOffsets(gpu.Handle, ref info);
        if (r == Nvml.Success)
            return mhz != 0;
        Fail(type == Nvml.ClockGraphics ? "Setting the core clock offset" : "Setting the memory clock offset", r);
        return touched;
    }

    /// <summary>A power limit in milliwatts inside the card's range, or null when the card's range makes no sense
    /// (unread, or its minimum above its maximum), in which case nothing should be written.</summary>
    internal static uint? ClampPowerMw(int watts, uint minMw, uint maxMw)
    {
        if (maxMw == 0 || minMw > maxMw)
            return null;
        long mw = Math.Max(watts, 0) * 1000L;
        return (uint)Math.Clamp(mw, minMw, maxMw);
    }

    private void SetGpuFans(NvGpu gpu, int? pct, bool force = false)
    {
        if (pct is null && gpu.FanPct is null && !force)
            return;
        if (pct == gpu.FanPct && !force)
            return;
        for (uint f = 0; f < gpu.FanCount; f++)
        {
            int r = pct is { } p
                ? Nvml.DeviceSetFanSpeed(gpu.Handle, f, (uint)ClampPct(p, gpu.FanMin, gpu.FanMax))
                : Nvml.DeviceSetDefaultFanSpeed(gpu.Handle, f);
            if (r != Nvml.Success)
            {
                Fail("Setting the graphics card's fans", r);
                return;
            }
        }
        gpu.FanPct = pct;
    }

    private void SetBoardFan(BoardFan fan, int? pct, bool force = false)
    {
        if ((pct == fan.Pct && !force) || (pct is null && fan.Pct is null && !force))
            return;
        try
        {
            if (pct is { } p)
                fan.Control.SetSoftware(ClampPct(p, fan.Min, fan.Max));
            else
                fan.Control.SetDefault();
            fan.Pct = pct;
        }
        catch (Exception ex)
        {
            Error($"Setting {fan.Name} failed: {ex.Message}");
        }
    }

    /// <summary>
    /// Back to stock: everything this run changed, or with <paramref name="all"/> everything it can reach (after
    /// FrameCulprit stopped while tuned and this is a new run that doesn't know what the old one did).
    /// </summary>
    public void Reset(bool all)
    {
        foreach (NvGpu gpu in _gpus)
        {
            if (all || gpu.PowerTouched)
                Try(() => Nvml.DeviceSetPowerManagementLimit(gpu.Handle, gpu.PowerDefaultMw));
            if (gpu.Offsets && (all || gpu.CoreTouched))
                SetOffset(gpu, Nvml.ClockGraphics, 0, gpu.CoreRange, false);
            if (gpu.Offsets && (all || gpu.MemTouched))
                SetOffset(gpu, Nvml.ClockMem, 0, gpu.MemRange, false);
            if (gpu.FanCount > 0 && (all || gpu.FanPct is not null))
                SetGpuFans(gpu, null, force: true);
            gpu.PowerTouched = gpu.CoreTouched = gpu.MemTouched = false;
            gpu.Expected = null;
            // Accept the next Apply whatever its seq.
            gpu.Seq = -1;
        }

        foreach (BoardFan fan in _boardFans)
        {
            if (all || fan.Pct is not null)
                SetBoardFan(fan, null, force: true);
        }

        void Try(Func<int> write)
        {
            int r = write();
            if (r != Nvml.Success)
                Fail("Resetting the graphics card", r);
        }
    }

    private bool Touched => _gpus.Any(g => g.PowerTouched || g.CoreTouched || g.MemTouched || g.FanPct is not null)
        || _boardFans.Any(f => f.Pct is not null);

    /// <summary>Goes back to stock if FrameCulprit stopped sending commands. Call once a second.</summary>
    public void CheckWatchdog()
    {
        if (!Enabled || !Touched || _clock.ElapsedMilliseconds - _lastCommandMs < WatchdogMs)
            return;
        Wire.Log("warn", "No word from FrameCulprit for 10 s: tuning back to stock.");
        Reset(all: false);
        _watchdog = true;
    }

    /// <summary>What's applied now, read back from the hardware. Notices a driver reset and reapplies fan speeds
    /// the driver or firmware took back.</summary>
    public TuningSample Sample()
    {
        // A support aid: LibreHardwareMonitor's full report (sensors and Super I/O registers) after a few updates.
        // It goes to FrameCulprit's log, never to a file named from outside: this process may run elevated.
        if (_reportIn > 0 && --_reportIn == 0)
            Wire.Log("report", computer.GetReport());

        List<NvGpuState> gpus = [];
        List<FanState> fans = [];
        foreach (NvGpu gpu in _gpus)
        {
            NvGpu.Values now = gpu.Read();
            if (gpu.Expected is { } expected && now != expected)
            {
                // The driver went back to stock by itself: it reset (usually after a crash). Forget our values so
                // nothing is written again until FrameCulprit sends a new seq.
                if (now.IsStock(gpu.PowerDefaultMw) || now.Lost)
                    _driverReset = true;
                else
                    Error("Another app changed the graphics card's settings, so FrameCulprit stopped tuning it.");
                gpu.Expected = null;
                gpu.PowerTouched = gpu.CoreTouched = gpu.MemTouched = false;
                if (now.Lost)
                    RestartNvml();
            }

            gpus.Add(new NvGpuState(gpu.Index, (int)Math.Round(now.PowerMw / 1000.0), now.CoreMhz, now.MemMhz, gpu.Seq));
            if (gpu.FanCount > 0)
                fans.Add(GpuFanState(gpu));
        }

        foreach (BoardFan fan in _boardFans)
        {
            bool software = fan.Control.ControlMode == ControlMode.Software;
            if (fan.Pct is not null && !software)
                SetBoardFan(fan, fan.Pct, force: true);
            fans.Add(new FanState(fan.Id, Round(fan.Rpm?.Value), Round(fan.Duty.Value), fan.Pct is not null && software));
        }

        TuningSample sample = new(gpus, fans, _driverReset, _watchdog, _error);
        _driverReset = _watchdog = false;
        _error = null;
        return sample;
    }

    private FanState GpuFanState(NvGpu gpu)
    {
        int pctSum = 0, rpmSum = 0, rpmCount = 0;
        bool manual = gpu.FanCount > 0;
        for (uint f = 0; f < gpu.FanCount; f++)
        {
            if (Nvml.DeviceGetFanSpeed(gpu.Handle, f, out uint pct) == Nvml.Success)
                pctSum += (int)pct;
            Nvml.FanSpeedInfo info = Nvml.FanSpeedInfo.For(f);
            if (gpu.HasRpm && Nvml.DeviceGetFanSpeedRpm(gpu.Handle, ref info) == Nvml.Success)
            {
                rpmSum += (int)info.Speed;
                rpmCount++;
            }
            else
            {
                gpu.HasRpm = false;
            }
            manual &= Nvml.DeviceGetFanControlPolicy(gpu.Handle, f, out uint policy) == Nvml.Success && policy == Nvml.FanPolicyManual;
        }

        // A driver reset hands the fans back to the driver; FrameCulprit still wants them, so set them again.
        if (gpu.FanPct is not null && !manual)
        {
            Wire.Log("info", $"{gpu.Name}: the driver took the fans back; setting {gpu.FanPct}% again.");
            SetGpuFans(gpu, gpu.FanPct, force: true);
        }
        return new FanState(gpu.FanId, rpmCount > 0 ? rpmSum / rpmCount : null, pctSum / (int)gpu.FanCount, gpu.FanPct is not null);
    }

    private void RestartNvml()
    {
        Nvml.Shutdown();
        _nvml = false;
        StartNvml();
    }

    private void Fail(string what, int result) => Error($"{what} failed: it {Nvml.Describe(result)}.");

    /// <summary>Reported with the next sample; logged once until it changes.</summary>
    private void Error(string text)
    {
        _error = _error is null ? text : _error.Contains(text, StringComparison.Ordinal) ? _error : $"{_error} {text}";
        if (text != _lastLogged)
            Wire.Log("warn", text);
        _lastLogged = text;
    }

    internal static int ClampPct(int pct, int min, int max) => Math.Clamp(pct, Math.Max(0, min), Math.Min(100, Math.Max(min, max)));

    internal static string GroupOf(string hardwareType) => hardwareType switch
    {
        "Motherboard" or "SuperIO" or "EmbeddedController" => "motherboard",
        "GpuAmd" or "GpuIntel" or "GpuNvidia" => "gpu",
        _ => "other",
    };

    /// <summary>LibreHardwareMonitor names a header's speed sensor after the board's label when it knows it
    /// ("CPU Fan"); the control is just "Fan Control #1".</summary>
    internal static string FanName(string? rpmName, string controlName) =>
        string.IsNullOrWhiteSpace(rpmName) ? controlName : rpmName;

    private static int? Round(float? v) => v is { } f && float.IsFinite(f) ? (int)MathF.Round(f) : null;

    private sealed class BoardFan(string id, string name, string group, IControl control, ISensor duty, ISensor? rpm)
    {
        public string Id { get; } = id;
        public string Name { get; } = name;
        public string Group { get; } = group;
        public IControl Control { get; } = control;
        public ISensor Duty { get; } = duty;
        public ISensor? Rpm { get; } = rpm;
        public int Min { get; } = (int)MathF.Ceiling(control.MinSoftwareValue);
        public int Max { get; } = (int)MathF.Floor(control.MaxSoftwareValue);

        /// <summary>What FrameCulprit set; null while the board drives it.</summary>
        public int? Pct { get; set; }
    }

    private sealed class NvGpu
    {
        public NvGpu(int index, IntPtr handle)
        {
            Index = index;
            Handle = handle;
            Name = Nvml.DeviceName(handle);
            FanId = $"nvml/{index}";
            Nvml.DeviceGetPowerManagementLimitConstraints(handle, out PowerMinMw, out PowerMaxMw);
            if (Nvml.DeviceGetPowerManagementDefaultLimit(handle, out uint def) == Nvml.Success)
                PowerDefaultMw = def;
            Nvml.ClockOffset core = Nvml.ClockOffset.For(Nvml.ClockGraphics);
            Nvml.ClockOffset mem = Nvml.ClockOffset.For(Nvml.ClockMem);
            Offsets = Nvml.DeviceGetClockOffsets(handle, ref core) == Nvml.Success
                && Nvml.DeviceGetClockOffsets(handle, ref mem) == Nvml.Success;
            CoreRange = (core.MinClockOffsetMhz, core.MaxClockOffsetMhz);
            MemRange = (mem.MinClockOffsetMhz, mem.MaxClockOffsetMhz);
            if (Nvml.DeviceGetNumFans(handle, out uint fans) == Nvml.Success)
                FanCount = fans;
            if (FanCount > 0 && Nvml.DeviceGetMinMaxFanSpeed(handle, out uint min, out uint max) == Nvml.Success)
                (FanMin, FanMax) = ((int)min, (int)max);
        }

        public int Index { get; }
        public IntPtr Handle { get; }
        public string Name { get; }
        public string FanId { get; }
        public readonly uint PowerMinMw;
        public readonly uint PowerMaxMw;
        public uint PowerDefaultMw { get; }
        public bool Offsets { get; }
        public (int Min, int Max) CoreRange { get; }
        public (int Min, int Max) MemRange { get; }
        public uint FanCount { get; }
        public int FanMin { get; } = 0;
        public int FanMax { get; } = 100;
        public bool HasRpm { get; set; } = true;

        public long Seq { get; set; } = -1;
        public bool PowerTouched { get; set; }
        public bool CoreTouched { get; set; }
        public bool MemTouched { get; set; }
        public int? FanPct { get; set; }
        public Values? Expected { get; set; }

        public NvGpuCaps Caps => new(
            Index,
            Name,
            (int)(PowerMinMw / 1000),
            (int)(PowerMaxMw / 1000),
            (int)Math.Round(PowerDefaultMw / 1000.0),
            Offsets,
            CoreRange.Min,
            CoreRange.Max,
            MemRange.Min,
            MemRange.Max);

        public readonly record struct Values(uint PowerMw, int CoreMhz, int MemMhz, bool Lost)
        {
            public bool IsStock(uint defaultMw) => Math.Abs((long)PowerMw - defaultMw) < 1000 && CoreMhz == 0 && MemMhz == 0;
        }

        public Values Read()
        {
            int r = Nvml.DeviceGetPowerManagementLimit(Handle, out uint mw);
            bool lost = r == Nvml.GpuIsLost;
            int coreMhz = 0, memMhz = 0;
            if (Offsets)
            {
                Nvml.ClockOffset core = Nvml.ClockOffset.For(Nvml.ClockGraphics);
                Nvml.ClockOffset mem = Nvml.ClockOffset.For(Nvml.ClockMem);
                lost |= Nvml.DeviceGetClockOffsets(Handle, ref core) == Nvml.GpuIsLost;
                lost |= Nvml.DeviceGetClockOffsets(Handle, ref mem) == Nvml.GpuIsLost;
                (coreMhz, memMhz) = (core.ClockOffsetMhz, mem.ClockOffsetMhz);
            }
            return new Values(mw, coreMhz, memMhz, lost);
        }
    }
}
