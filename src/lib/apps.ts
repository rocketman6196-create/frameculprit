import type { AppRow } from "../bindings/AppRow";
import type { Impact } from "../bindings/Impact";
import type { Protection } from "../bindings/Protection";
import { DASH } from "./format";

export const IMPACT_PILL: Record<Impact, { cls: string; label: string }> = {
  high: { cls: "hot", label: "High" },
  medium: { cls: "warm", label: "Medium" },
  low: { cls: "normal", label: "Low" },
};

export const PROTECTION_TEXT: Record<Protection, string> = {
  antiCheat: "Your game needs this running. Closing it would end your match, so it's always protected.",
  launcher: "A game launcher. Closing it while you play can close the game too.",
  chat: "Voice chat, on your protected list (Settings).",
  antivirus: "Antivirus, on your protected list (Settings).",
  audio: "Audio software, on your protected list (Settings). Closing it can cut your sound or mic.",
  listed: "On your protected list (Settings).",
};

export function cpuText(pct: number): string {
  return pct < 0.1 ? "0" : pct < 10 ? pct.toFixed(1) : pct.toFixed(0);
}

export function gpuText(pct: number | null): string {
  if (pct == null) return DASH;
  return pct < 0.5 ? "0" : pct.toFixed(0);
}

/** "640 MB", "1.6 GB". */
export function ramText(mb: number): string {
  return mb >= 1024 ? `${(mb / 1024).toFixed(1)} GB` : `${Math.round(mb)} MB`;
}

export type Confirm =
  | { kind: "one"; row: AppRow; untilGameEnds: boolean }
  | { kind: "bulk"; rows: AppRow[] }
  | { kind: "force"; row: AppRow };

/** Title, body and button text for each confirmation. Nothing is ever closed without one of these. */
export function confirmCopy(c: Confirm, game: string | null): { title: string; body: string; action: string; danger: boolean } {
  const g = game ?? "the game";
  switch (c.kind) {
    case "one":
      return c.untilGameEnds
        ? {
            title: `Close ${c.row.name} until the game ends?`,
            body: `${c.row.name} closes now and FrameCulprit reopens it when ${g} exits. Anything waiting to sync will sync then.`,
            action: "Close until game ends",
            danger: false,
          }
        : {
            title: `Close ${c.row.name}?`,
            body: "FrameCulprit asks it to exit the way Windows does when you sign out, so it can save first. Anything it can't save may be lost.",
            action: "Close",
            danger: false,
          };
    case "bulk": {
      const sync = c.rows.filter((r) => r.action === "closeUntilGameEnds").map((r) => r.name);
      const reopen = sync.length ? ` ${sync.join(", ")} will reopen when ${g} exits.` : "";
      return {
        title: `Close ${c.rows.length} app${c.rows.length === 1 ? "" : "s"}?`,
        body: `Each one is asked to exit the way Windows does when you sign out, so it can save first.${reopen} Protected apps and apps that might hold unsaved work are left alone.`,
        action: `Close ${c.rows.length}`,
        danger: false,
      };
    }
    case "force":
      return {
        title: `Force close ${c.row.name}?`,
        body: `${c.row.name} didn't close when asked. Forcing it ends it immediately, and anything unsaved in it is lost.`,
        action: "Force close",
        danger: true,
      };
  }
}

/** Short summary after closing: "Closed Spotify and OneDrive." */
export function closedSummary(names: string[]): string | null {
  if (names.length === 0) return null;
  const list = names.length <= 2 ? names.join(" and ") : `${names.slice(0, -1).join(", ")} and ${names.at(-1)}`;
  return `Closed ${list}.`;
}
