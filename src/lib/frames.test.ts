import { describe, expect, it } from "vitest";
import { FrameBuffer, GRAPH_WINDOW_MS, columns, niceScale } from "./frames";

function batch(captureId: number, frames: [number, number][]) {
  return { captureId, frames, stutters: [] };
}

describe("frame buffer", () => {
  it("keeps only the last 60 seconds", () => {
    const b = new FrameBuffer();
    const frames: [number, number][] = [];
    for (let t = 0; t <= 70_000; t += 10) frames.push([t, 10]);
    b.push(batch(1, frames));
    expect(b.latest()).toBe(70_000);
    expect(b.t[b.first]).toBeGreaterThanOrEqual(70_000 - GRAPH_WINDOW_MS);
    expect(b.length).toBe(6001);
  });

  it("starts over when a new capture begins", () => {
    const b = new FrameBuffer();
    b.push(batch(1, [[50_000, 5]]));
    b.push(batch(2, [[10, 6]]));
    expect(b.length).toBe(1);
    expect(b.ms[b.first]).toBe(6);
  });
});

describe("graph columns", () => {
  it("keeps every spike when many frames share a pixel", () => {
    const b = new FrameBuffer();
    const frames: [number, number][] = [];
    for (let t = 0; t < 60_000; t += 4) frames.push([t, t === 30_000 ? 48 : 4]);
    b.push(batch(1, frames));
    const cols = columns(b, 60_000, 600);
    const peak = Math.max(...cols.map((c) => c?.max ?? 0));
    expect(peak).toBe(48);
    expect(cols[300]?.min).toBe(4);
  });
});

describe("axis scale", () => {
  it("rounds to clean ticks with at most five steps", () => {
    expect(niceScale(18)).toEqual({ max: 20, step: 5 });
    expect(niceScale(42)).toEqual({ max: 50, step: 10 });
    expect(niceScale(3)).toEqual({ max: 4, step: 1 });
    expect(niceScale(130)).toEqual({ max: 150, step: 50 });
  });
});
