import { describe, expect, it } from "vitest";
import {
  barFraction,
  gb,
  ghz,
  installedGb,
  pct,
  fileName,
  recordingRate,
  sessionClock,
  shortCpuName,
  shortGpuName,
  tempBarRange,
  tempShort,
  toUnit,
} from "./format";

describe("hardware names", () => {
  it("shortens CPU names", () => {
    expect(shortCpuName("Intel(R) Core(TM) i5-14400")).toBe("Intel Core i5-14400");
    expect(shortCpuName("AMD Ryzen 7 7800X3D 8-Core Processor")).toBe("AMD Ryzen 7 7800X3D");
    expect(shortCpuName("Intel(R) Core(TM) i7-8700K CPU @ 3.70GHz")).toBe("Intel Core i7-8700K");
    expect(shortCpuName(null)).toBe("Unknown CPU");
  });

  it("drops the vendor prefix from GPU names", () => {
    expect(shortGpuName("NVIDIA GeForce RTX 3060")).toBe("GeForce RTX 3060");
    expect(shortGpuName("AMD Radeon RX 7800 XT")).toBe("Radeon RX 7800 XT");
    expect(shortGpuName("Intel(R) Arc(TM) A770 Graphics")).toBe("Arc(TM) A770 Graphics");
  });
});

describe("temperature", () => {
  it("converts to Fahrenheit", () => {
    expect(toUnit(100, "f")).toBe(212);
    expect(toUnit(0, "f")).toBe(32);
    expect(toUnit(64, "c")).toBe(64);
  });

  it("formats short temperatures and missing values", () => {
    expect(tempShort(64.6, "c")).toBe("65°");
    expect(tempShort(100, "f")).toBe("212°");
    expect(tempShort(null, "c")).toBe("—");
    expect(tempShort(Number.NaN, "c")).toBe("—");
  });
});

describe("numbers", () => {
  it("formats clocks, memory and percentages", () => {
    expect(ghz(4712)).toBe("4.71");
    expect(ghz(0)).toBe("—");
    expect(gb(12288)).toBe("12.0");
    expect(gb(131072)).toBe("128");
    expect(installedGb(32613)).toBe("32 GB");
    expect(pct(37.46)).toBe("37");
    expect(pct(null)).toBe("—");
  });
});

describe("temperature bar", () => {
  it("clamps the fill to the bar", () => {
    const [min, max] = tempBarRange(100);
    expect(barFraction(20, min, max)).toBe(0);
    expect(barFraction(65, min, max)).toBe(0.5);
    expect(barFraction(150, min, max)).toBe(1);
    expect(barFraction(10, 10, 10)).toBe(0);
  });
});

describe("session clock", () => {
  it("formats minutes and hours", () => {
    expect(sessionClock(0)).toBe("0:00");
    expect(sessionClock(247_000)).toBe("4:07");
    expect(sessionClock(3_753_000)).toBe("1:02:33");
    expect(sessionClock(-5)).toBe("0:00");
  });

  it("names the file at the end of a path", () => {
    expect(fileName(String.raw`C:\Users\x\Videos\FrameCulprit\CS2 recording.mp4`)).toBe("CS2 recording.mp4");
    expect(fileName("a/b/c.csv")).toBe("c.csv");
    expect(fileName("plain.txt")).toBe("plain.txt");
  });

  it("says how many of a recording's frames are new", () => {
    expect(recordingRate(60, 60)).toBe("60 FPS");
    expect(recordingRate(59.4, 60)).toBe("60 FPS");
    expect(recordingRate(50.2, 50)).toBe("50 FPS");
    expect(recordingRate(60, 144)).toBe("60 of 144 FPS");
    expect(recordingRate(0, 60)).toBe("0 of 60 FPS");
  });
});
