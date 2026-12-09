import { describe, expect, it } from "vitest";
import type { FanView } from "../bindings/FanView";
import type { TuningStatus } from "../bindings/TuningStatus";
import { addPoint, baseline, curvePct, defaultSetting, mhz, movePoint, newSetName, offsetRange, removePoint, sameDraft } from "./tuning";

const pts = [
  { tempC: 40, pct: 30 },
  { tempC: 60, pct: 50 },
  { tempC: 80, pct: 90 },
];

const gpuFan: FanView = { id: "nvml/0", name: "RTX 3060 fans", group: "gpu", rpm: 1200, pct: 40, minPct: 30, maxPct: 100, controlled: false };
const caseFan: FanView = { id: "/lpc/nct6798d/0/control/1", name: "CPU Fan", group: "motherboard", rpm: 900, pct: 35, minPct: 0, maxPct: 100, controlled: false };

describe("fan curves", () => {
  it("interpolates and stays flat past the ends, like the backend", () => {
    expect(curvePct(pts, 10)).toBe(30);
    expect(curvePct(pts, 70)).toBe(70);
    expect(curvePct(pts, 99)).toBe(90);
  });

  it("keeps points between their neighbours", () => {
    const moved = movePoint(pts, 1, 95, 99);
    expect(moved[1]).toEqual({ tempC: 79, pct: 90 });
    expect(movePoint(pts, 0, 0, -5)[0]).toEqual({ tempC: 20, pct: 0 });
    expect(pts[1]).toEqual({ tempC: 60, pct: 50 });
  });

  it("adds points on the curve and never below two", () => {
    expect(addPoint(pts, 50)).toEqual([pts[0], { tempC: 50, pct: 40 }, pts[1], pts[2]]);
    expect(addPoint(pts, 60)).toBe(pts);
    expect(removePoint(removePoint(pts, 0), 0)).toHaveLength(2);
  });

  it("picks what a fan most likely cools", () => {
    expect(defaultSetting(gpuFan)).toMatchObject({ source: "gpu", mode: "auto", minPct: 30, criticalC: 85 });
    expect(defaultSetting(caseFan)).toMatchObject({ source: "cpu", minPct: 25 });
    expect(defaultSetting({ ...caseFan, name: "System Fan #2" }).source).toBe("hottest");
  });
});

describe("drafts", () => {
  const status = {
    appliedGpu: { powerLimitW: null, coreOffsetMhz: 0, memOffsetMhz: 0 },
    fansOn: false,
    trialSet: null,
    defaultSet: "My fans",
    fanSets: [{ name: "My fans", fans: [{ ...defaultSetting(gpuFan), mode: "curve" as const }] }],
    fans: [gpuFan, caseFan],
  } as unknown as TuningStatus;

  it("fills in every fan and compares by value", () => {
    const d = baseline(status);
    expect(d.set.fans.map((f) => [f.fanId, f.mode])).toEqual([
      ["nvml/0", "curve"],
      ["/lpc/nct6798d/0/control/1", "auto"],
    ]);
    expect(sameDraft(d, baseline(status))).toBe(true);
    expect(sameDraft(d, { ...d, fansOn: true })).toBe(false);
  });

  it("names new sets and formats offsets", () => {
    expect(newSetName(status.fanSets)).toBe("Fan set 2");
    expect(newSetName([{ name: "fan set 2", fans: [] }])).toBe("Fan set 3");
    expect(mhz(50)).toBe("+50 MHz");
    expect(mhz(-100)).toBe("−100 MHz");
  });

  it("limits offsets to the card and to FrameCulprit's range", () => {
    const caps = { powerMinW: 100, powerMaxW: 170, powerDefaultW: 170, offsets: true, coreMinMhz: -1000, coreMaxMhz: 1000, memMinMhz: -2000, memMaxMhz: 6000 };
    expect(offsetRange(caps, "core")).toEqual([-500, 300]);
    expect(offsetRange({ ...caps, memMaxMhz: 1500 }, "mem")).toEqual([-1000, 1500]);
  });
});
