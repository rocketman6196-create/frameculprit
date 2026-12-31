import type { StutterCause } from "../bindings/StutterCause";
import type { TempUnit } from "../bindings/TempUnit";
import type { Timeline } from "../bindings/Timeline";
import type { TimelineStutter } from "../bindings/TimelineStutter";
import { fps, gb, pct, sessionClock, tempShort } from "./format";
import { causeLabel } from "./verdict";

/** Whether a list has anything to draw. */
export function hasData(values: (number | null)[]): boolean {
  return values.some((v) => v != null);
}

/** An SVG path through the values, broken at gaps. A value alone between two gaps is a dot-length line. */
export function linePath(values: (number | null)[], x: (i: number) => number, y: (v: number) => number): string {
  let d = "";
  values.forEach((v, i) => {
    if (v == null) return;
    const at = `${x(i).toFixed(1)},${y(v).toFixed(1)}`;
    if (values[i - 1] != null) d += `L${at}`;
    else d += values[i + 1] != null ? `M${at}` : `M${at}h1`;
  });
  return d;
}

/** Strokes from the average FPS down to the slowest frame of each step. */
export function dipPath(t: Timeline, x: (i: number) => number, y: (v: number) => number): string {
  let d = "";
  t.fps.forEach((avg, i) => {
    const worst = t.worstMs[i];
    if (avg == null || worst == null || worst <= 0) return;
    const low = 1000 / worst;
    if (low < avg) d += `M${x(i).toFixed(1)},${y(avg).toFixed(1)}V${y(low).toFixed(1)}`;
  });
  return d;
}

/** A tidy axis around the values: its ends and the lines to draw, at most four. `from` fixes the lower end. */
export function axis(values: (number | null)[], from?: number): { min: number; max: number; ticks: number[] } {
  const known = values.filter((v): v is number => v != null);
  const hi = Math.max(...known, (from ?? -Infinity) + 1);
  const lo = from ?? Math.min(...known);
  for (const step of [1, 2, 5, 10, 20, 25, 50, 100, 200, 250, 500, 1000]) {
    const min = Math.floor(lo / step) * step;
    const max = Math.max(Math.ceil(hi / step), min / step + 1) * step;
    const lines = Math.round((max - min) / step);
    if (lines <= 3) return { min, max, ticks: Array.from({ length: lines + 1 }, (_, i) => min + i * step) };
  }
  return { min: lo, max: hi, ticks: [lo, hi] };
}

/** Round times for the axis, in seconds: at most seven of them, starting at 0. */
export function timeTicks(totalS: number): number[] {
  const step = [10, 30, 60, 120, 300, 600, 900, 1800, 3600, 7200, 14_400].find((s) => totalS / s <= 6) ?? 28_800;
  return Array.from({ length: Math.floor(totalS / step) + 1 }, (_, i) => i * step);
}

/** The stutters near a moment, the longest first. */
export function stuttersNear(stutters: TimelineStutter[], atS: number, withinS: number): TimelineStutter[] {
  return stutters.filter((s) => Math.abs(s.atS - atS) <= withinS).sort((a, b) => b.ms - a.ms);
}

/** "Stutter of 90 ms at 31:24: Disk I/O · steam.exe". Its own time, since the moment pointed at can be a few seconds off. */
export function stutterText(s: TimelineStutter): string {
  const cause: StutterCause | null = s.kind && { kind: s.kind, process: s.process, detail: "" };
  return `Stutter of ${Math.round(s.ms)} ms at ${clock(s.atS)}: ${cause ? causeLabel(cause) : "cause not checked"}`;
}

/** What was measured at one step, as [what, value] pairs; only what there is a reading for. */
export function readings(t: Timeline, i: number, unit: TempUnit): [string, string][] {
  const out: [string, string][] = [];
  const add = (label: string, v: number | null | undefined, text: (v: number) => string) => {
    if (v != null) out.push([label, text(v)]);
  };
  add("FPS", t.fps[i], fps);
  add("slowest frame", t.worstMs[i], (v) => `${Math.round(v)} ms`);
  add("GPU", t.gpuC[i], (v) => tempShort(v, unit));
  add("GPU load", t.gpuPct[i], (v) => `${pct(v)}%`);
  add("CPU", t.cpuC[i], (v) => tempShort(v, unit));
  add("CPU load", t.cpuPct[i], (v) => `${pct(v)}%`);
  add("VRAM", t.vramMb[i], (v) => `${gb(v)} GB`);
  add("RAM", t.ramMb[i], (v) => `${gb(v)} GB`);
  return out;
}

export const clock = (seconds: number) => sessionClock(seconds * 1000);
