import type { OverlayPreset } from "../bindings/OverlayPreset";

/** The overlay sparkline covers this much recent time. */
export const SPARK_WINDOW_MS = 10_000;
export const SPARK_BUCKETS = 60;

/** What each preset shows. */
export type Parts = {
  lows: "none" | "1%" | "both";
  frameTime: boolean;
  spark: boolean;
  tiles: ("cpu" | "gpu" | "ram" | "ping")[];
  loads: boolean;
  footer: boolean;
  /** Panel opacity: streamer captures need a solid panel to stay readable over busy scenes. */
  solid: boolean;
  compact: boolean;
};

export const PRESETS: Record<OverlayPreset, Parts> = {
  standard: { lows: "both", frameTime: false, spark: true, tiles: ["cpu", "gpu", "ram", "ping"], loads: false, footer: false, solid: false, compact: false },
  esportsMinimal: { lows: "1%", frameTime: false, spark: false, tiles: ["ping"], loads: false, footer: false, solid: false, compact: true },
  streamer: { lows: "1%", frameTime: false, spark: true, tiles: ["cpu", "gpu"], loads: false, footer: false, solid: true, compact: false },
  benchmarkNerd: { lows: "both", frameTime: true, spark: true, tiles: ["cpu", "gpu", "ram", "ping"], loads: true, footer: true, solid: false, compact: false },
};

export const PRESET_LABEL: Record<OverlayPreset, string> = {
  standard: "Standard",
  esportsMinimal: "Esports minimal",
  streamer: "Streamer",
  // Stored as benchmarkNerd, its name until benchmarks were removed in 1.2.0, so saved settings keep loading.
  benchmarkNerd: "Everything",
};

/**
 * Worst frame time per bucket over the last 10 s, oldest first; `null` where no frames arrived. Taking the
 * worst keeps every spike visible however small the sparkline is.
 */
export function sparkBuckets(t: number[], ms: number[], latest: number, n = SPARK_BUCKETS): (number | null)[] {
  const out: (number | null)[] = new Array(n).fill(null);
  const from = latest - SPARK_WINDOW_MS;
  const per = SPARK_WINDOW_MS / n;
  for (let i = 0; i < t.length; i++) {
    const at = t[i];
    const v = ms[i];
    if (at === undefined || v === undefined) continue;
    const b = Math.floor((at - from) / per);
    if (b < 0 || b >= n) continue;
    const cur = out[b];
    if (cur == null || v > cur) out[b] = v;
  }
  return out;
}
