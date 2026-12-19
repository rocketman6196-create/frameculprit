import type { DlssDoubt } from "../bindings/DlssDoubt";
import type { DlssMode } from "../bindings/DlssMode";
import type { DlssResult } from "../bindings/DlssResult";
import type { FramesView } from "../bindings/FramesView";

/** The rows of the comparison, and what to set in the game before measuring each. */
export const DLSS_ROWS: { mode: DlssMode; label: string; set: string }[] = [
  { mode: "off", label: "Without DLSS", set: "Upscaling off (native), Frame Generation off" },
  { mode: "on", label: "With DLSS", set: "DLSS on, Frame Generation off" },
  { mode: "frameGen", label: "DLSS + Frame Generation", set: "Both on" },
];

/** What a result that doesn't fit its row means. */
export const DLSS_DOUBT: Record<DlssDoubt, string> = {
  generatedFrames: "Generated frames were seen: turn Frame Generation off and measure again.",
  noGeneratedFrames:
    "No generated frames seen. Frame Generation was off, or it spaces them so evenly that they can't be told apart.",
};

/** FPS on screen compared with the result without DLSS, as "+64%"; null without both. */
export function dlssGain(results: DlssResult[], mode: DlssMode): string | null {
  const base = results.find((r) => r.mode === "off")?.fps;
  const now = results.find((r) => r.mode === mode)?.fps;
  if (mode === "off" || base == null || now == null || base <= 0) return null;
  const change = Math.round((now / base - 1) * 100);
  return `${change < 0 ? "−" : "+"}${Math.abs(change)}%`;
}

export type FrameSplit = { total: number; rendered: number; generated: number; hidden: number };

/** The whole numbers shown for "54 = 22 + 32", which always add up. Null when no generated frames are noticed. */
export function frameSplit(f: Pick<FramesView, "avgFps" | "renderedFps" | "hiddenFps"> | null | undefined): FrameSplit | null {
  if (f?.avgFps == null || f.renderedFps == null) return null;
  const total = Math.round(f.avgFps);
  const rendered = Math.min(Math.round(f.renderedFps), total);
  return { total, rendered, generated: total - rendered, hidden: Math.round(f.hiddenFps ?? 0) };
}
