import { describe, expect, it } from "vitest";
import type { Timeline } from "../bindings/Timeline";
import { axis, dipPath, linePath, readings, stutterText, stuttersNear, timeTicks } from "./timeline";

const id = (v: number) => v;

const timeline = (patch: Partial<Timeline>): Timeline => ({
  stepS: 1,
  fps: [],
  worstMs: [],
  cpuC: [],
  gpuC: [],
  cpuPct: [],
  gpuPct: [],
  vramMb: [],
  ramMb: [],
  stutters: [],
  ...patch,
});

describe("timeline", () => {
  it("breaks the line at gaps and still shows a value on its own", () => {
    expect(linePath([1, 2, null, 4, null, 6, 7], id, id)).toBe("M0.0,1.0L1.0,2.0M3.0,4.0h1M5.0,6.0L6.0,7.0");
    expect(linePath([null, null], id, id)).toBe("");
  });

  it("draws a dip only where a frame was slower than the average", () => {
    const t = timeline({ fps: [60, 60, null], worstMs: [100, 10, 100] });
    expect(dipPath(t, id, id)).toBe("M0.0,60.0V10.0");
  });

  it("picks tidy axes", () => {
    expect(axis([57, 143], 0)).toEqual({ min: 0, max: 150, ticks: [0, 50, 100, 150] });
    expect(axis([61, null, 74])).toEqual({ min: 60, max: 75, ticks: [60, 65, 70, 75] });
    // One steady value still needs a height.
    const flat = axis([70, 70]);
    expect(flat.max).toBeGreaterThan(flat.min);
    expect(axis([0, 0], 0).max).toBeGreaterThan(0);
  });

  it("puts at most seven round times on the axis", () => {
    expect(timeTicks(60)).toEqual([0, 10, 20, 30, 40, 50, 60]);
    expect(timeTicks(38 * 60)).toEqual([0, 600, 1200, 1800]);
    for (const s of [61, 600, 5000, 12_480, 90_000]) expect(timeTicks(s).length).toBeLessThanOrEqual(7);
  });

  it("finds the stutters at a moment, longest first, and names the cause", () => {
    const s = (atS: number, ms: number) => ({ atS, ms, kind: "diskIo" as const, process: "steam.exe" });
    const near = stuttersNear([s(5, 40), s(10, 30), s(11, 90), s(20, 200)], 10, 1);
    expect(near.map((x) => x.ms)).toEqual([90, 30]);
    expect(stutterText(near[0]!)).toBe("Stutter of 90 ms at 0:11: Disk I/O · steam.exe");
    expect(stutterText({ atS: 0, ms: 50.4, kind: null, process: null })).toBe("Stutter of 50 ms at 0:00: cause not checked");
  });

  it("lists only what there is a reading for", () => {
    const t = timeline({ fps: [59.6], worstMs: [null], cpuC: [null], gpuC: [66], ramMb: [16_384] });
    expect(readings(t, 0, "f")).toEqual([
      ["FPS", "60"],
      ["GPU", "151°"],
      ["RAM", "16.0 GB"],
    ]);
  });
});
