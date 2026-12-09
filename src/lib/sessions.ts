import type { SessionReport } from "../bindings/SessionReport";
import type { VerdictKind } from "../bindings/VerdictKind";

/** "8 min", "1 h 05 min". */
export function duration(seconds: number): string {
  const m = Math.round(seconds / 60);
  if (m < 60) return `${Math.max(1, m)} min`;
  return `${Math.floor(m / 60)} h ${String(m % 60).padStart(2, "0")} min`;
}

/** "Today 21:14", "Yesterday 18:02", "Mon 13 Oct 20:40". */
export function when(ms: number, now = Date.now()): string {
  const d = new Date(ms);
  const time = d.toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" });
  const day = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const diff = Math.round((day(new Date(now)) - day(d)) / 86_400_000);
  if (diff === 0) return `Today ${time}`;
  if (diff === 1) return `Yesterday ${time}`;
  return `${d.toLocaleDateString(undefined, { weekday: "short", day: "numeric", month: "short" })} ${time}`;
}

export const VERDICT_LABEL: Record<VerdictKind, string> = {
  gpuBound: "GPU-bound",
  cpuBound: "CPU-bound",
  capped: "FPS-capped",
  throttling: "Throttling",
  vramFull: "VRAM full",
  ramPressure: "RAM pressure",
  unclear: "No single bottleneck",
};

/** "Mostly GPU-bound (82%)". */
export function verdictSummary(kind: VerdictKind | null, share: number | null): string | null {
  if (!kind) return null;
  return `Mostly ${VERDICT_LABEL[kind]}${share != null ? ` (${Math.round(share * 100)}%)` : ""}`;
}

/**
 * Name for a report in lists and charts: the game. A benchmark run saved before 1.2.0 (benchmarks were removed
 * then; the saved runs still open) also carries its label, "Benchmark · 60 s".
 */
export function reportTitle(r: SessionReport): string {
  return r.kind === "benchmark" ? `${r.gameName} · ${r.label ?? "Benchmark"}` : r.gameName;
}
