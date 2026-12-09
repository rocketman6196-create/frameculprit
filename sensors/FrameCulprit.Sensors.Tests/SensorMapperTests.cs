using FrameCulprit.Sensors;

namespace FrameCulprit.Sensors.Tests;

public class SensorMapperTests
{
    // Shapes recorded from LibreHardwareMonitor on an Intel 14th-gen CPU (elevated, PawnIO installed).
    private static readonly Reading[] IntelCpu =
    [
        new("Load", "CPU Total", 12.5f),
        new("Temperature", "Core #1", 61f),
        new("Temperature", "Core #1 Distance to TjMax", 39f),
        new("Temperature", "CPU Package", 64f),
        new("Temperature", "Core Max", 66f),
        new("Power", "CPU Package", 48.2f),
        new("Power", "CPU Cores", 40.1f),
    ];

    [Fact]
    public void Intel_cpu_uses_package_temperature_and_power()
    {
        CpuSample cpu = SensorMapper.MapCpu(IntelCpu);

        Assert.Equal(64f, cpu.TempC);
        Assert.Equal(48.2f, cpu.PackagePowerW);
    }

    [Fact]
    public void Intel_tjmax_is_core_temperature_plus_distance()
    {
        Assert.Equal(100f, SensorMapper.MapCpu(IntelCpu).TjMaxC);
    }

    [Fact]
    public void Amd_cpu_falls_back_to_tctl_tdie_and_package_power()
    {
        Reading[] amd =
        [
            new("Temperature", "Core (Tctl/Tdie)", 72.4f),
            new("Temperature", "CCD1 (Tdie)", 68f),
            new("Power", "Package", 88f),
        ];

        CpuSample cpu = SensorMapper.MapCpu(amd);

        Assert.Equal(72.4f, cpu.TempC);
        Assert.Equal(88f, cpu.PackagePowerW);
        Assert.Null(cpu.TjMaxC);
    }

    [Fact]
    public void Missing_or_nan_sensors_map_to_null()
    {
        Reading[] readings =
        [
            new("Temperature", "CPU Package", float.NaN),
            new("Power", "CPU Package", null),
        ];

        CpuSample cpu = SensorMapper.MapCpu(readings);

        Assert.Null(cpu.TempC);
        Assert.Null(cpu.PackagePowerW);
    }

    [Fact]
    public void Nvidia_gpu_maps_core_hotspot_load_and_vram_in_megabytes()
    {
        Reading[] nvidia =
        [
            new("Temperature", "GPU Core", 58f),
            new("Temperature", "GPU Hot Spot", 71f),
            new("Load", "GPU Core", 97f),
            new("Load", "GPU Memory Controller", 40f),
            new("SmallData", "GPU Memory Used", 6144f),
            new("SmallData", "GPU Memory Total", 12288f),
            new("Clock", "GPU Core", 1882f),
            new("Power", "GPU Package", 165f),
        ];

        GpuSample gpu = SensorMapper.MapGpu("/gpu-nvidia/0", nvidia);

        Assert.Equal("/gpu-nvidia/0", gpu.Id);
        Assert.Equal(58f, gpu.TempC);
        Assert.Equal(71f, gpu.HotspotC);
        Assert.Equal(97f, gpu.LoadPct);
        Assert.Equal(6144f, gpu.VramUsedMb);
        Assert.Equal(12288f, gpu.VramTotalMb);
        Assert.Equal(1882f, gpu.ClockMhz);
        Assert.Equal(165f, gpu.PowerW);
    }

    [Fact]
    public void Vram_reported_in_gigabytes_is_converted()
    {
        Reading[] readings =
        [
            new("Data", "GPU Memory Used", 6f),
            new("Data", "GPU Memory Total", 12f),
        ];

        GpuSample gpu = SensorMapper.MapGpu("g", readings);

        Assert.Equal(6144f, gpu.VramUsedMb);
        Assert.Equal(12288f, gpu.VramTotalMb);
    }

    [Fact]
    public void Gpu_without_hotspot_reports_null_hotspot()
    {
        // Consumer NVIDIA cards only expose hotspot through the PawnIO driver.
        Reading[] readings = [new("Temperature", "GPU Core", 60f)];

        Assert.Null(SensorMapper.MapGpu("g", readings).HotspotC);
    }

    [Fact]
    public void Vram_falls_back_to_d3d_dedicated_memory()
    {
        Reading[] readings =
        [
            new("SmallData", "D3D Dedicated Memory Used", 900f),
        ];

        Assert.Equal(900f, SensorMapper.MapGpu("g", readings).VramUsedMb);
    }
}
