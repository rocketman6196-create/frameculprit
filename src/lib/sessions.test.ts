import { describe, expect, it } from "vitest";
import type { SessionReport } from "../bindings/SessionReport";
import { duration, reportTitle, verdictSummary, when } from "./sessions";

describe("session formatting", () => {
  it("formats durations", () => {
    expect(duration(30)).toBe("1 min");
    expect(duration(42 * 60)).toBe("42 min");
    expect(duration(65 * 60)).toBe("1 h 05 min");
  });

  it("says today and yesterday", () => {
    const now = new Date(2026, 9, 17, 22, 0).getTime();
    expect(when(new Date(2026, 9, 17, 21, 14).getTime(), now)).toMatch(/^Today /);
    expect(when(new Date(2026, 9, 16, 23, 59).getTime(), now)).toMatch(/^Yesterday /);
    expect(when(new Date(2026, 9, 13, 20, 40).getTime(), now)).not.toMatch(/Today|Yesterday/);
  });

  it("summarises the verdict", () => {
    expect(verdictSummary("gpuBound", 0.82)).toBe("Mostly GPU-bound (82%)");
    expect(verdictSummary(null, null)).toBeNull();
  });

  it("names a report by its game, and an old benchmark run by its label too", () => {
    expect(reportTitle({ kind: "session", gameName: "CS2", label: null } as SessionReport)).toBe("CS2");
    expect(reportTitle({ kind: "benchmark", gameName: "CS2", label: "Benchmark · 60 s" } as SessionReport)).toBe("CS2 · Benchmark · 60 s");
    expect(reportTitle({ kind: "benchmark", gameName: "CS2", label: null } as SessionReport)).toBe("CS2 · Benchmark");
  });
});
