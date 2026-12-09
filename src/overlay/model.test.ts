import { describe, expect, it } from "vitest";
import { PRESETS, sparkBuckets } from "./model";

describe("overlay", () => {
  it("keeps the worst frame in each sparkline bucket", () => {
    const t = [0, 100, 150, 9_950, 10_000];
    const ms = [5, 6, 30, 4, 7];
    const b = sparkBuckets(t, ms, 10_000, 10);
    expect(b[0]).toBe(30);
    expect(b[9]).toBe(4);
    expect(b.slice(1, 9).every((v) => v === null)).toBe(true);
    expect(b.length).toBe(10);
  });

  it("presets match the brief", () => {
    expect(PRESETS.standard.tiles).toEqual(["cpu", "gpu", "ram", "ping"]);
    expect(PRESETS.standard.spark && PRESETS.standard.lows === "both").toBe(true);
    expect(PRESETS.esportsMinimal.spark).toBe(false);
    expect(PRESETS.streamer.solid).toBe(true);
    expect(PRESETS.benchmarkNerd.frameTime && PRESETS.benchmarkNerd.loads).toBe(true);
  });
});
