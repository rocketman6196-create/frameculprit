import type { CurvePoint } from "../bindings/CurvePoint";
import type { FanSet } from "../bindings/FanSet";
import type { FanSetting } from "../bindings/FanSetting";
import type { FanView } from "../bindings/FanView";
import type { GpuCaps } from "../bindings/GpuCaps";
import type { GpuTune } from "../bindings/GpuTune";
import type { TempSource } from "../bindings/TempSource";
import type { TuningStatus } from "../bindings/TuningStatus";

// Mirrors crates/core/src/tuning.rs; the backend clamps and cleans up everything again.
export const CORE_RANGE: [number, number] = [-500, 300];
export const MEM_RANGE: [number, number] = [-1000, 2000];
export const MIN_POINTS = 2;
export const MAX_POINTS = 8;
/** The curve editor's temperature axis, °C. */
export const AXIS_C: [number, number] = [20, 100];
/** The range the backend accepts for the temperature at which a fan goes to 100%. */
export const CRITICAL_C: [number, number] = [50, 110];

export const SOURCE_LABEL: Record<TempSource, string> = {
  cpu: "CPU",
  gpu: "GPU",
  gpuHotspot: "GPU hot spot",
  hottest: "Hotter of CPU and GPU",
};

export function defaultCurve(source: TempSource): CurvePoint[] {
  const p = (tempC: number, pct: number) => ({ tempC, pct });
  switch (source) {
    case "gpu":
      return [p(40, 30), p(60, 45), p(70, 60), p(78, 80), p(83, 100)];
    case "gpuHotspot":
      return [p(50, 30), p(70, 45), p(80, 60), p(90, 80), p(95, 100)];
    default:
      return [p(40, 30), p(60, 45), p(72, 65), p(82, 85), p(88, 100)];
  }
}

export function defaultCritical(source: TempSource): number {
  return source === "gpu" ? 85 : source === "gpuHotspot" ? 100 : 90;
}

/** A new fan's settings: still on Auto, with a gentle curve on what it most likely cools. */
export function defaultSetting(fan: FanView): FanSetting {
  const source: TempSource = fan.group === "gpu" ? "gpu" : /cpu|pump|aio/i.test(fan.name) ? "cpu" : "hottest";
  return {
    fanId: fan.id,
    mode: "auto",
    fixedPct: 50,
    source,
    points: defaultCurve(source),
    minPct: Math.max(25, fan.minPct),
    criticalC: defaultCritical(source),
  };
}

/** Linear between points, flat beyond the ends (as the backend computes it). */
export function curvePct(points: CurvePoint[], tempC: number): number {
  const first = points[0];
  const last = points[points.length - 1];
  if (!first || !last) return 100;
  if (tempC <= first.tempC) return first.pct;
  if (tempC >= last.tempC) return last.pct;
  for (let i = 1; i < points.length; i++) {
    const a = points[i - 1];
    const b = points[i];
    if (a && b && tempC <= b.tempC) {
      const span = b.tempC - a.tempC;
      return a.pct + (span > 0 ? (tempC - a.tempC) / span : 1) * (b.pct - a.pct);
    }
  }
  return last.pct;
}

/**
 * Moves point `i`, keeping the curve valid: between its neighbours' temperatures (1 °C apart) and never slower
 * than the point before or faster than the one after.
 */
export function movePoint(points: CurvePoint[], i: number, tempC: number, pct: number): CurvePoint[] {
  const before = points[i - 1];
  const after = points[i + 1];
  const lo = before ? before.tempC + 1 : AXIS_C[0];
  const hi = after ? after.tempC - 1 : AXIS_C[1];
  const minPct = before ? before.pct : 0;
  const maxPct = after ? after.pct : 100;
  const next = points.slice();
  next[i] = {
    tempC: Math.round(clamp(tempC, lo, hi)),
    pct: Math.round(clamp(pct, minPct, maxPct)),
  };
  return next;
}

/** Adds a point on the curve at `tempC`, if there's room. */
export function addPoint(points: CurvePoint[], tempC: number): CurvePoint[] {
  const t = Math.round(clamp(tempC, AXIS_C[0], AXIS_C[1]));
  if (points.length >= MAX_POINTS || points.some((p) => p.tempC === t)) return points;
  return [...points, { tempC: t, pct: Math.round(curvePct(points, t)) }].sort((a, b) => a.tempC - b.tempC);
}

export function removePoint(points: CurvePoint[], i: number): CurvePoint[] {
  return points.length <= MIN_POINTS ? points : points.filter((_, j) => j !== i);
}

/** The offset ranges FrameCulprit allows on this card: the card's own, inside FrameCulprit's. */
export function offsetRange(caps: GpuCaps, kind: "core" | "mem"): [number, number] {
  return kind === "core"
    ? [Math.max(caps.coreMinMhz, CORE_RANGE[0]), Math.min(caps.coreMaxMhz, CORE_RANGE[1])]
    : [Math.max(caps.memMinMhz, MEM_RANGE[0]), Math.min(caps.memMaxMhz, MEM_RANGE[1])];
}

export function mhz(offset: number): string {
  return `${offset > 0 ? "+" : offset < 0 ? "−" : "±"}${Math.abs(offset)} MHz`;
}

export type Draft = { gpu: GpuTune; fansOn: boolean; set: FanSet };

/** Every fan the PC has, in the set, with defaults for fans the set doesn't mention yet. */
export function withAllFans(set: FanSet, fans: FanView[]): FanSet {
  return {
    name: set.name,
    fans: fans.map((f) => set.fans.find((s) => s.fanId === f.id) ?? defaultSetting(f)),
  };
}

/** What's running now, as an editable draft: the set being tried, else the chosen one. */
export function baseline(t: TuningStatus, setName?: string): Draft {
  const name = setName ?? t.defaultSet;
  const set = t.trialSet ?? t.fanSets.find((s) => s.name === name) ?? { name, fans: [] };
  return { gpu: t.appliedGpu, fansOn: t.fansOn, set: withAllFans(set, t.fans) };
}

export function sameDraft(a: Draft, b: Draft): boolean {
  return JSON.stringify(a) === JSON.stringify(b);
}

/** A fresh set name: "My fans 2", "My fans 3"… */
export function newSetName(sets: FanSet[], base = "Fan set"): string {
  const taken = new Set(sets.map((s) => s.name.toLowerCase()));
  for (let n = 2; ; n++) {
    const name = `${base} ${n}`;
    if (!taken.has(name.toLowerCase())) return name;
  }
}

function clamp(v: number, lo: number, hi: number): number {
  return Math.min(hi, Math.max(lo, v));
}
