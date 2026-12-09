using FrameCulprit.Sensors;

namespace FrameCulprit.Sensors.Tests;

public class TunerTests
{
    [Fact]
    public void Commands_from_the_app_parse()
    {
        // Lines exactly as protocol.rs writes them.
        Command? apply = Wire.ParseCommand(
            """{"cmd":"apply","gpu":{"index":0,"seq":2,"powerLimitW":null,"coreOffsetMhz":50,"memOffsetMhz":0},"fans":[{"id":"nvml/0","pct":40},{"id":"/lpc/nct6798d/0/control/1","pct":null}]}""");
        ApplyCommand a = Assert.IsType<ApplyCommand>(apply);
        Assert.Equal(50, a.Gpu!.CoreOffsetMhz);
        Assert.Null(a.Gpu.PowerLimitW);
        Assert.Equal(2, a.Gpu.Seq);
        Assert.Equal(40, a.Fans![0].Pct);
        Assert.Null(a.Fans[1].Pct);

        Assert.True(Assert.IsType<TuningCommand>(Wire.ParseCommand("""{"cmd":"tuning","enabled":true,"fans":false}""")).Enabled);
        Assert.True(Assert.IsType<ResetCommand>(Wire.ParseCommand("""{"cmd":"reset","all":true}""")).All);
    }

    [Fact]
    public void Unknown_and_broken_commands_are_ignored()
    {
        Assert.Null(Wire.ParseCommand(""));
        Assert.Null(Wire.ParseCommand("""{"cmd":"future"}"""));
        Assert.Null(Wire.ParseCommand("{not json"));
    }

    [Fact]
    public void A_card_nothing_was_applied_to_reports_seq_minus_one()
    {
        // protocol.rs parses this exact line in `a_card_nothing_was_applied_to_still_parses`. The app once read
        // seq as unsigned and threw every such sample away, temperatures included.
        string line = Wire.Serialize(new SampleMessage(
            1,
            null,
            [new GpuSample("/gpu-nvidia/0", 41, null, null, null, null, null, null)],
            new TuningSample([new NvGpuState(0, 170, 0, 0, -1)], [], false, true, null)));
        Assert.Equal(
            """{"type":"sample","tMs":1,"cpu":null,"gpus":[{"id":"/gpu-nvidia/0","tempC":41,"hotspotC":null,"loadPct":null,"vramUsedMb":null,"vramTotalMb":null,"clockMhz":null,"powerW":null}],"tuning":{"gpus":[{"index":0,"powerLimitW":170,"coreOffsetMhz":0,"memOffsetMhz":0,"seq":-1}],"fans":[],"driverReset":false,"watchdog":true,"error":null}}""",
            line);
    }

    [Fact]
    public void Power_limits_stay_inside_the_card_range_or_are_left_alone()
    {
        Assert.Equal(150_000u, Tuner.ClampPowerMw(150, 100_000, 170_000));
        Assert.Equal(170_000u, Tuner.ClampPowerMw(400, 100_000, 170_000));
        Assert.Equal(100_000u, Tuner.ClampPowerMw(-5, 100_000, 170_000));
        // A range that was never read, or that is upside down, means nothing is written.
        Assert.Null(Tuner.ClampPowerMw(150, 0, 0));
        Assert.Null(Tuner.ClampPowerMw(150, 170_000, 100_000));
    }

    [Fact]
    public void Fan_speeds_stay_inside_the_fan_range()
    {
        Assert.Equal(30, Tuner.ClampPct(10, 30, 100));
        Assert.Equal(100, Tuner.ClampPct(140, 30, 100));
        Assert.Equal(55, Tuner.ClampPct(55, 0, 100));
        Assert.Equal(0, Tuner.ClampPct(-5, -10, 100));
    }

    [Fact]
    public void Fans_are_grouped_and_named()
    {
        Assert.Equal("motherboard", Tuner.GroupOf("SuperIO"));
        Assert.Equal("gpu", Tuner.GroupOf("GpuAmd"));
        Assert.Equal("other", Tuner.GroupOf("Cooler"));
        Assert.Equal("CPU Fan", Tuner.FanName("CPU Fan", "Fan Control #1"));
        Assert.Equal("Fan Control #2", Tuner.FanName(null, "Fan Control #2"));
    }

    [Fact]
    public void Nvml_struct_versions_carry_size_and_version()
    {
        Assert.Equal(24u | (1u << 24), Nvml.ClockOffset.For(Nvml.ClockGraphics).Version);
        Assert.Equal(12u | (1u << 24), Nvml.FanSpeedInfo.For(0).Version);
    }
}
