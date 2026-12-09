using System.Diagnostics;
using System.Security.Principal;
using LibreHardwareMonitor.Hardware;
using LibreHardwareMonitor.PawnIo;

namespace FrameCulprit.Sensors;

/// <summary>
/// FrameCulprit hardware sensor sidecar. Reads CPU and GPU sensors through LibreHardwareMonitor and writes
/// NDJSON to stdout. Reads commands from stdin (tuning, see <see cref="Tuner"/>) and exits when stdin closes, so it
/// never outlives the FrameCulprit app; anything tuning changed goes back to stock first.
///
/// Usage: frameculprit-sensors [--interval-ms 1000] [--no-driver]
/// </summary>
internal static class Program
{
    /// <summary>Held around every LibreHardwareMonitor update and every tuning call.</summary>
    private static readonly object Sync = new();

    private static Tuner? _tuner;

    private static int Main(string[] args)
    {
        int intervalMs = 1000;
        bool noDriver = false;
        for (int i = 0; i < args.Length; i++)
        {
            switch (args[i])
            {
                case "--interval-ms" when i + 1 < args.Length && int.TryParse(args[i + 1], out int ms):
                    intervalMs = Math.Clamp(ms, 250, 10_000);
                    i++;
                    break;
                case "--no-driver":
                    noDriver = true;
                    break;
            }
        }

        bool isAdmin = IsAdmin();
        bool pawnIoInstalled = SafeGet(() => PawnIo.IsInstalled, false);
        string? pawnIoVersion = SafeGet(() => PawnIo.Version?.ToString(), null);

        // CPU temperature and power need the PawnIO kernel driver, which can only be opened elevated.
        // Without it LibreHardwareMonitor's CPU path yields nothing useful (load and clock come from the
        // OS on the Rust side), so we don't enable it at all.
        bool driverEnabled = isAdmin && pawnIoInstalled && !noDriver;

        Wire.Send(new HelloMessage(Wire.ProtocolVersion, isAdmin, pawnIoInstalled, pawnIoVersion, driverEnabled));

        Computer computer = new()
        {
            IsCpuEnabled = driverEnabled,
            IsGpuEnabled = true,
        };

        try
        {
            computer.Open();
        }
        catch (Exception ex)
        {
            Wire.Log("error", $"Opening sensors failed: {ex.Message}");
        }

        foreach (IHardware hw in computer.Hardware)
            DisableHistory(hw);
        Wire.Send(BuildInventory(computer));

        Tuner tuner = new(computer, driverEnabled);
        _tuner = tuner;
        AppDomain.CurrentDomain.UnhandledException += (_, _) => ResetTuning();
        ReadCommands(tuner);

        Stopwatch clock = Stopwatch.StartNew();
        long next = 0;
        UpdateVisitor visitor = new();

        while (true)
        {
            try
            {
                lock (Sync)
                {
                    computer.Accept(visitor);
                    tuner.CheckWatchdog();
                    Wire.Send(BuildSample(computer, tuner.Enabled ? tuner.Sample() : null));
                }
            }
            catch (Exception ex)
            {
                Wire.Log("warn", $"Sensor update failed: {ex.Message}");
            }

            next += intervalMs;
            long wait = next - clock.ElapsedMilliseconds;
            if (wait < 0)
            {
                // Fell behind (machine was asleep or heavily loaded): resync instead of bursting.
                next = clock.ElapsedMilliseconds;
                wait = 0;
            }

            Thread.Sleep((int)wait);
        }
    }

    private static InventoryMessage BuildInventory(Computer computer)
    {
        CpuInventory? cpu = null;
        List<GpuInventory> gpus = [];

        foreach (IHardware hw in computer.Hardware)
        {
            switch (hw.HardwareType)
            {
                case HardwareType.Cpu when cpu is null:
                    cpu = new CpuInventory(hw.Name);
                    break;
                case HardwareType.GpuNvidia:
                    gpus.Add(new GpuInventory(hw.Identifier.ToString(), hw.Name, "nvidia"));
                    break;
                case HardwareType.GpuAmd:
                    gpus.Add(new GpuInventory(hw.Identifier.ToString(), hw.Name, "amd"));
                    break;
                case HardwareType.GpuIntel:
                    gpus.Add(new GpuInventory(hw.Identifier.ToString(), hw.Name, "intel"));
                    break;
            }
        }

        MemoryInventory? memory = SafeGet(() =>
        {
            MemoryDevice[] devices = computer.SMBios?.MemoryDevices ?? [];
            List<Module> modules = devices
                .Select(d => new Module(
                    MemoryInfo.TypeName(d.Type.ToString()),
                    (int)d.Size,
                    d.ConfiguredSpeed > 0 ? d.ConfiguredSpeed : d.Speed,
                    d.BankLocator,
                    d.DeviceLocator))
                .ToList();
            return MemoryInfo.Summarize(modules);
        }, null);

        return new InventoryMessage(cpu, gpus, memory);
    }

    private static SampleMessage BuildSample(Computer computer, TuningSample? tuning)
    {
        CpuSample? cpu = null;
        List<GpuSample> gpus = [];

        foreach (IHardware hw in computer.Hardware)
        {
            switch (hw.HardwareType)
            {
                case HardwareType.Cpu when cpu is null:
                    cpu = SensorMapper.MapCpu(Flatten(hw));
                    break;
                case HardwareType.GpuNvidia or HardwareType.GpuAmd or HardwareType.GpuIntel:
                    gpus.Add(SensorMapper.MapGpu(hw.Identifier.ToString(), Flatten(hw)));
                    break;
            }
        }

        double tMs = DateTimeOffset.UtcNow.ToUnixTimeMilliseconds();
        return new SampleMessage(tMs, cpu, gpus, tuning);
    }

    private static List<Reading> Flatten(IHardware hw)
    {
        List<Reading> readings = [];
        foreach (ISensor s in hw.Sensors)
            readings.Add(new Reading(s.SensorType.ToString(), s.Name, s.Value));
        foreach (IHardware sub in hw.SubHardware)
        foreach (ISensor s in sub.Sensors)
            readings.Add(new Reading(s.SensorType.ToString(), s.Name, s.Value));
        return readings;
    }

    /// <summary>LibreHardwareMonitor keeps a value history per sensor by default; we only need the latest value.</summary>
    internal static void DisableHistory(IHardware hw)
    {
        foreach (ISensor s in hw.Sensors)
            s.ValuesTimeWindow = TimeSpan.Zero;
        foreach (IHardware sub in hw.SubHardware)
        foreach (ISensor s in sub.Sensors)
            s.ValuesTimeWindow = TimeSpan.Zero;
    }

    /// <summary>
    /// Reads commands from stdin until it closes, which happens when FrameCulprit exits for any reason, crashes
    /// included (Windows closes the pipe). Then puts tuning back to stock and exits.
    /// </summary>
    private static void ReadCommands(Tuner tuner)
    {
        Thread reader = new(() =>
        {
            try
            {
                using StreamReader stdin = new(Console.OpenStandardInput());
                while (stdin.ReadLine() is { } line)
                {
                    if (Wire.ParseCommand(line) is not { } command)
                        continue;
                    lock (Sync)
                    {
                        try
                        {
                            tuner.Handle(command);
                        }
                        catch (Exception ex)
                        {
                            Wire.Log("error", $"Tuning command failed: {ex.Message}");
                        }
                    }
                }
            }
            catch
            {
                // Treat any stdin failure like EOF.
            }

            ResetTuning();
            Environment.Exit(0);
        })
        {
            IsBackground = true,
            Name = "stdin-commands",
        };
        reader.Start();
    }

    private static void ResetTuning()
    {
        if (_tuner is not { Enabled: true } tuner)
            return;
        // Waits for an update in progress; never longer than a few seconds, since nothing else holds the lock.
        if (!Monitor.TryEnter(Sync, TimeSpan.FromSeconds(3)))
            return;
        try
        {
            tuner.Reset(all: false);
        }
        catch
        {
            // Best effort on the way out.
        }
        finally
        {
            Monitor.Exit(Sync);
        }
    }

    private static bool IsAdmin()
    {
        using WindowsIdentity identity = WindowsIdentity.GetCurrent();
        return new WindowsPrincipal(identity).IsInRole(WindowsBuiltInRole.Administrator);
    }

    private static T SafeGet<T>(Func<T> get, T fallback)
    {
        try
        {
            return get();
        }
        catch (Exception ex)
        {
            Wire.Log("warn", ex.Message);
            return fallback;
        }
    }

    private sealed class UpdateVisitor : IVisitor
    {
        public void VisitComputer(IComputer computer) => computer.Traverse(this);

        public void VisitHardware(IHardware hardware)
        {
            hardware.Update();
            foreach (IHardware sub in hardware.SubHardware)
                sub.Accept(this);
        }

        public void VisitSensor(ISensor sensor)
        {
        }

        public void VisitParameter(IParameter parameter)
        {
        }
    }
}
