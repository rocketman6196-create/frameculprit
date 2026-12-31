import type { CauseKind } from "../bindings/CauseKind";
import type { Confidence } from "../bindings/Confidence";
import type { StutterCause } from "../bindings/StutterCause";
import type { Verdict } from "../bindings/Verdict";

const CAUSE: Record<CauseKind, string> = {
  backgroundApp: "Background app",
  cpuSpike: "CPU spike",
  diskIo: "Disk I/O",
  network: "Network burst",
  shaderCompile: "Possible shader compile",
  gpuFrame: "The GPU took longer",
  gameFrame: "The game took longer",
  unknown: "Unknown cause",
};

/** Short label for a stutter chip: "Disk I/O · steam.exe", "OneDrive.exe woke up", "Possible shader compile". */
export function causeLabel(cause: StutterCause): string {
  if (cause.kind === "backgroundApp" && cause.process) return `${cause.process} woke up`;
  const base = CAUSE[cause.kind];
  return cause.process && cause.kind !== "shaderCompile" ? `${base} · ${cause.process}` : base;
}

/** Tooltip for a stutter chip. */
export function stutterHint(ms: number, medianMs: number, cause: StutterCause | null): string {
  const head = `Stutter: ${ms.toFixed(0)} ms against a usual ${medianMs.toFixed(1)} ms.`;
  if (!cause) return `${head} FrameCulprit wasn't sampling the PC at that moment, so it can't say what caused it.`;
  if (cause.kind === "unknown") return `${head} ${cause.detail}`;
  return `${head} ${CAUSE[cause.kind]}: ${cause.detail}`;
}

const CONFIDENCE: Record<Confidence, string> = { high: "High", medium: "Medium", low: "Low" };

/** "High confidence · held 9 of the last 10 s". */
export function confidenceLine(v: Verdict): string | null {
  if (v.state !== "ready" || !v.confidence) return null;
  const held = v.seconds > 0 ? ` · held ${v.seconds} of the last ${v.windowSeconds} s` : "";
  return `${CONFIDENCE[v.confidence]} confidence${held}`;
}

/** Text for the status pill; it always carries a word so status never depends on color alone. */
export function verdictPill(v: Verdict): { cls: string; label: string } {
  if (v.state === "noGame") return { cls: "idle", label: "Waiting" };
  if (v.state === "collecting") return { cls: "idle", label: "Analysing" };
  if (v.status === "hot") return { cls: "hot", label: "Problem" };
  if (v.status === "warm") return { cls: "warm", label: "Worth a look" };
  return { cls: "normal", label: v.kind === "unclear" ? "No clear limit" : "Healthy" };
}
