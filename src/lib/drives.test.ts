import { describe, expect, it } from "vitest";
import type { DriveView } from "../bindings/DriveView";
import { rate, size, worst } from "./drives";

const d = (tempStatus: DriveView["tempStatus"]): DriveView => ({
  number: 0,
  name: "x",
  kind: "NVMe SSD",
  letters: [],
  tempC: null,
  tempStatus,
  hotC: 70,
  readMbS: null,
  writeMbS: null,
  activePct: null,
  usedGb: null,
  totalGb: null,
});

describe("drives", () => {
  it("formats speeds and sizes", () => {
    expect(rate(0.41)).toBe("420 KB/s");
    expect(rate(3.21)).toBe("3.2 MB/s");
    expect(rate(48.4)).toBe("48 MB/s");
    expect(rate(1650)).toBe("1.6 GB/s");
    expect(rate(null)).toBe("—");
    expect(rate(0)).toBe("0 MB/s");
    expect(size(476.9)).toBe("477 GB");
    expect(size(1862)).toBe("1.8 TB");
  });

  it("picks the hottest status", () => {
    expect(worst([d("normal"), d("warm"), d(null)])).toBe("warm");
    expect(worst([d(null)])).toBeNull();
  });
});
