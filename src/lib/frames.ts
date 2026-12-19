// Frame-time history for the graph. Kept outside React state on purpose: at 240 FPS that's 240 updates a
// second, and only the canvas needs them.
import type { FrameBatch } from "../bindings/FrameBatch";
import type { StutterMark } from "../bindings/StutterMark";

export const GRAPH_WINDOW_MS = 60_000;

export class FrameBuffer {
  t: number[] = [];
  ms: number[] = [];
  stutters: StutterMark[] = [];
  captureId = -1;
  private start = 0;

  get length(): number {
    return this.t.length - this.start;
  }

  /** Index of the first frame inside the window (use with `t`/`ms`). */
  get first(): number {
    return this.start;
  }

  latest(): number | null {
    return this.t[this.t.length - 1] ?? null;
  }

  clear(): void {
    this.t = [];
    this.ms = [];
    this.stutters = [];
    this.start = 0;
  }

  push(batch: FrameBatch): void {
    // A new PresentMon capture restarts its clock at zero, so old points would land in the wrong place.
    if (batch.captureId !== this.captureId) {
      this.clear();
      this.captureId = batch.captureId;
    }
    for (const [t, ms] of batch.frames) {
      this.t.push(t);
      this.ms.push(ms);
    }
    this.stutters.push(...batch.stutters);
    this.trim();
  }

  private trim(): void {
    const latest = this.latest();
    if (latest == null) return;
    const cutoff = latest - GRAPH_WINDOW_MS;
    while ((this.t[this.start] ?? Infinity) < cutoff) this.start++;
    // Compact occasionally instead of shifting arrays on every frame.
    if (this.start > 20_000) {
      this.t = this.t.slice(this.start);
      this.ms = this.ms.slice(this.start);
      this.start = 0;
    }
    this.stutters = this.stutters.filter((s) => s.tMs >= cutoff);
  }
}

export const frameBuffer = new FrameBuffer();

type Listener = () => void;
const listeners = new Set<Listener>();

export function pushFrames(batch: FrameBatch): void {
  frameBuffer.push(batch);
  listeners.forEach((l) => l());
}

export function resetFrames(): void {
  frameBuffer.clear();
  frameBuffer.captureId = -1;
  listeners.forEach((l) => l());
}

export function onFrames(listener: Listener): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

export type Column = { min: number; max: number; mean: number; t: number };

/**
 * Reduces frames to one min/max/mean column per pixel so the graph costs the same at 60 or 600 FPS while
 * every spike still shows (the max of each column is kept).
 */
export function columns(buf: FrameBuffer, latest: number, width: number): (Column | null)[] {
  const out: (Column | null)[] = new Array(width).fill(null);
  const from = latest - GRAPH_WINDOW_MS;
  const perPx = GRAPH_WINDOW_MS / width;
  const sums = new Array(width).fill(0);
  const counts = new Array(width).fill(0);
  for (let i = buf.first; i < buf.t.length; i++) {
    const t = buf.t[i];
    const v = buf.ms[i];
    if (t === undefined || v === undefined) continue;
    const x = Math.floor((t - from) / perPx);
    if (x < 0 || x >= width) continue;
    const c = out[x];
    if (c) {
      if (v < c.min) c.min = v;
      if (v > c.max) c.max = v;
    } else {
      out[x] = { min: v, max: v, mean: v, t };
    }
    sums[x] += v;
    counts[x]++;
  }
  for (let x = 0; x < width; x++) {
    const c = out[x];
    if (c) c.mean = sums[x] / counts[x];
  }
  return out;
}

/** A clean upper bound for the ms axis and its tick step. */
export function niceScale(maxMs: number): { max: number; step: number } {
  const steps = [1, 2, 2.5, 5, 10, 20, 25, 50, 100, 200, 250, 500];
  const target = Math.max(maxMs, 4);
  for (const step of steps) {
    const max = Math.ceil(target / step) * step;
    if (max / step <= 5) return { max, step };
  }
  return { max: Math.ceil(target / 1000) * 1000, step: 1000 };
}
