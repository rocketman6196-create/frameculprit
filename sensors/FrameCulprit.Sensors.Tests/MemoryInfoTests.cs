using FrameCulprit.Sensors;

namespace FrameCulprit.Sensors.Tests;

public class MemoryInfoTests
{
    [Theory]
    [InlineData("P0 CHANNEL A", "DIMM 1", "P0 CHANNEL B", "DIMM 1")]
    [InlineData("BANK 0", "Controller0-ChannelA-DIMM0", "BANK 1", "Controller0-ChannelB-DIMM0")]
    [InlineData("CH A", "DIMM0", "CH B", "DIMM0")]
    public void Two_named_channels_are_dual_channel(string bank1, string dev1, string bank2, string dev2)
    {
        Module[] modules =
        [
            new("DDR5", 16384, 5600, bank1, dev1),
            new("DDR5", 16384, 5600, bank2, dev2),
        ];

        (string? mode, bool inferred) = MemoryInfo.ChannelMode(modules);

        Assert.Equal("Dual-channel", mode);
        Assert.False(inferred);
    }

    [Fact]
    public void Two_modules_on_the_same_channel_are_single_channel()
    {
        Module[] modules =
        [
            new("DDR4", 8192, 3200, "CHANNEL A", "DIMM 0"),
            new("DDR4", 8192, 3200, "CHANNEL A", "DIMM 1"),
        ];

        Assert.Equal("Single-channel", MemoryInfo.ChannelMode(modules).Mode);
    }

    [Fact]
    public void Unlabelled_pair_is_inferred_dual_channel()
    {
        Module[] modules =
        [
            new("DDR4", 8192, 3200, "BANK 0", "DIMM_1"),
            new("DDR4", 8192, 3200, "BANK 1", "DIMM_2"),
        ];

        (string? mode, bool inferred) = MemoryInfo.ChannelMode(modules);

        Assert.Equal("Dual-channel", mode);
        Assert.True(inferred);
    }

    [Fact]
    public void Summary_ignores_empty_slots_and_uses_slowest_speed()
    {
        Module[] modules =
        [
            new("DDR5", 16384, 5600, "CHANNEL A", "DIMM 0"),
            new(null, 0, 0, "CHANNEL A", "DIMM 1"),
            new("DDR5", 16384, 5200, "CHANNEL B", "DIMM 0"),
            new(null, 0, 0, "CHANNEL B", "DIMM 1"),
        ];

        MemoryInventory? inv = MemoryInfo.Summarize(modules);

        Assert.NotNull(inv);
        Assert.Equal("DDR5", inv.Type);
        Assert.Equal(5200, inv.SpeedMts);
        Assert.Equal(2, inv.Modules);
        Assert.Equal(32768, inv.TotalMb);
        Assert.Equal("Dual-channel", inv.ChannelMode);
    }

    [Fact]
    public void No_modules_means_no_inventory()
    {
        Assert.Null(MemoryInfo.Summarize([]));
    }
}
