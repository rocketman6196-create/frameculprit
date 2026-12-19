import type { RecordingKind } from "../bindings/RecordingKind";

export const KIND_LABEL: Record<RecordingKind, string> = { replay: "Replay", recording: "Recording" };

/** A video's length as a player shows it: "0:22", "12:04", "1:02:03". */
export function clipLength(seconds: number): string {
  const s = Math.max(0, Math.round(seconds));
  const two = (n: number) => String(n).padStart(2, "0");
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  return h > 0 ? `${h}:${two(m)}:${two(s % 60)}` : `${m}:${two(s % 60)}`;
}

/**
 * The frame rate to suggest when the chosen one makes choppy video: 60, or the screen's own rate if that is lower.
 * Null when the choice is fine, or when the screen's rate isn't known. Nothing above 60 is suggested: it costs a lot
 * of space, and most video sites stop there.
 */
export function smootherRate(fps: number, screenHz: number | null | undefined): number | null {
  const best = Math.min(60, screenHz ?? 0);
  return fps < best ? best : null;
}

/** "640 KB", "48 MB", "1.2 GB" (powers of 1024, as Explorer counts). */
export function fileSize(bytes: number): string {
  const kb = bytes / 1024;
  if (kb < 1024) return `${Math.max(1, Math.round(kb))} KB`;
  const mb = kb / 1024;
  if (mb < 1024) return `${Math.round(mb)} MB`;
  const gb = mb / 1024;
  return `${gb < 10 ? gb.toFixed(1) : Math.round(gb)} GB`;
}
