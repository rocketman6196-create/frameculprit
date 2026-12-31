import { describe, expect, it } from "vitest";
import type { Verdict } from "../bindings/Verdict";
import { capFromSuggestion, tipsFor } from "./tips";
import { causeLabel, confidenceLine, stutterHint, verdictPill } from "./verdict";

const ready: Verdict = {
  state: "ready",
  kind: "gpuBound",
  headline: "GPU-bound · healthy",
  status: "normal",
  confidence: "high",
  explanation: "",
  suggestion: null,
  evidence: [],
  also: [],
  seconds: 9,
  windowSeconds: 10,
};

describe("stutter causes", () => {
  it("names the process except for shader compiles", () => {
    expect(causeLabel({ kind: "diskIo", process: "steam.exe", detail: "" })).toBe("Disk I/O · steam.exe");
    expect(causeLabel({ kind: "shaderCompile", process: "x", detail: "" })).toBe("Possible shader compile");
    expect(causeLabel({ kind: "gpuFrame", process: null, detail: "" })).toBe("The GPU took longer");
    expect(causeLabel({ kind: "gameFrame", process: null, detail: "" })).toBe("The game took longer");
    expect(causeLabel({ kind: "unknown", process: null, detail: "" })).toBe("Unknown cause");
    expect(causeLabel({ kind: "backgroundApp", process: "OneDrive.exe", detail: "" })).toBe("OneDrive.exe woke up");
  });

  it("says when there was nothing to check", () => {
    expect(stutterHint(40, 4.2, null)).toContain("wasn't sampling");
    expect(stutterHint(40, 4.2, { kind: "network", process: null, detail: "Jumped." })).toBe(
      "Stutter: 40 ms against a usual 4.2 ms. Network burst: Jumped.",
    );
  });
});

describe("verdict display", () => {
  it("shows confidence only when ready", () => {
    expect(confidenceLine(ready)).toBe("High confidence · held 9 of the last 10 s");
    expect(confidenceLine({ ...ready, state: "collecting" })).toBeNull();
  });

  it("always labels the pill in words", () => {
    expect(verdictPill(ready).label).toBe("Healthy");
    expect(verdictPill({ ...ready, status: "hot" })).toEqual({ cls: "hot", label: "Problem" });
    expect(verdictPill({ ...ready, kind: "unclear" }).label).toBe("No clear limit");
    expect(verdictPill({ ...ready, state: "noGame" }).cls).toBe("idle");
  });
});

describe("settings tips", () => {
  it("uses hand-written tips for known games", () => {
    const t = tipsFor("VALORANT-Win64-Shipping.exe", "cpuBound", 225)!;
    expect(t.generic).toBe(false);
    expect(t.tips[0]!.setting).toBe("Multithreaded Rendering");
    expect(t.tips.at(-1)!.change).toBe("On, Max FPS Always 225");
    expect(tipsFor("cs2.exe", "cpuBound", 270)!.tips.at(-1)!.change).toBe("fps_max 270");
    expect(tipsFor("r5apex_dx12.exe", "vramFull", null)!.tips[0]!.setting).toBe("Texture Streaming Budget");
  });

  it("falls back to generic advice", () => {
    expect(tipsFor("cs2.exe", "unclear", null)!.generic).toBe(true);
    expect(tipsFor("somegame.exe", "gpuBound", null)!.title).toBe("Settings to try");
    expect(tipsFor("cs2.exe", "capped", null)).toBeNull();
    expect(tipsFor(null, null, null)).toBeNull();
  });

  it("reads the suggested cap", () => {
    expect(capFromSuggestion("Cap FPS at about 225 for steadier frame times")).toBe(225);
    expect(capFromSuggestion("Set an FPS cap a little below")).toBeNull();
  });
});
