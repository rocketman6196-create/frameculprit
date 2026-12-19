import { describe, expect, it } from "vitest";
import { clipLength, fileSize, smootherRate } from "./recordings";

describe("recordings", () => {
  it("suggests 60 FPS when the chosen rate makes choppy video, and nothing otherwise", () => {
    expect(smootherRate(30, 60)).toBe(60);
    expect(smootherRate(30, 144)).toBe(60);
    expect(smootherRate(30, 50)).toBe(50);
    expect(smootherRate(60, 144)).toBeNull();
    expect(smootherRate(120, 60)).toBeNull();
    expect(smootherRate(30, null)).toBeNull();
  });

  it("shows lengths the way a video player does", () => {
    expect(clipLength(0)).toBe("0:00");
    expect(clipLength(7.4)).toBe("0:07");
    expect(clipLength(59.6)).toBe("1:00");
    expect(clipLength(724)).toBe("12:04");
    expect(clipLength(3723)).toBe("1:02:03");
  });

  it("shows sizes in the units Explorer uses", () => {
    expect(fileSize(0)).toBe("1 KB");
    expect(fileSize(640 * 1024)).toBe("640 KB");
    expect(fileSize(48 * 1024 * 1024)).toBe("48 MB");
    expect(fileSize(1.25 * 1024 ** 3)).toBe("1.3 GB");
    expect(fileSize(12 * 1024 ** 3)).toBe("12 GB");
  });
});
