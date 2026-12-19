import { describe, expect, it } from "vitest";
import type { DlssResult } from "../bindings/DlssResult";
import { dlssGain, frameSplit } from "./dlss";

const result = (mode: DlssResult["mode"], fps: number): DlssResult => ({
  mode,
  fps,
  measuredMs: 0,
  seconds: 30,
  renderedFps: null,
  low1Fps: null,
  doubt: null,
});

describe("dlss comparison", () => {
  it("gives the gain over the result without DLSS", () => {
    const all = [result("off", 40), result("on", 66), result("frameGen", 38)];
    expect(dlssGain(all, "on")).toBe("+65%");
    expect(dlssGain(all, "frameGen")).toBe("−5%");
    expect(dlssGain(all, "off")).toBeNull();
    expect(dlssGain([result("on", 66)], "on")).toBeNull();
    expect(dlssGain([result("off", 40)], "on")).toBeNull();
  });

  it("splits the FPS into numbers that add up", () => {
    expect(frameSplit({ avgFps: 54.4, renderedFps: 21.6, hiddenFps: 0 })).toEqual({ total: 54, rendered: 22, generated: 32, hidden: 0 });
    expect(frameSplit({ avgFps: 60.5, renderedFps: 30.5, hiddenFps: 0 })).toMatchObject({ total: 61, rendered: 31, generated: 30 });
    expect(frameSplit({ avgFps: 54, renderedFps: null, hiddenFps: null })).toBeNull();
    expect(frameSplit(null)).toBeNull();
  });
});
