import type { Culprit } from "../bindings/Culprit";
import type { GameInsights } from "../bindings/GameInsights";
import type { Shift } from "../bindings/Shift";
import { fps } from "./format";

const plural = (n: number, one: string) => `${n} ${one}${n === 1 ? "" : "s"}`;

/** "a", "a and b", "a, b and c". */
export function listOf(items: string[]): string {
  return items.length < 2 ? (items[0] ?? "") : `${items.slice(0, -1).join(", ")} and ${items[items.length - 1]}`;
}

/** "18 stutters in 4 of 10 sessions". */
export function culpritCount(c: Culprit, checked: number): string {
  return `${plural(c.stutters, "stutter")} in ${c.sessions} of ${plural(checked, "session")}`;
}

/** "Chance alone would give about 3." */
export function chanceText(c: Culprit): string {
  const n = Math.round(c.byChance);
  return n < 1 ? "By chance it would be hardly any." : `By chance it would be about ${n}.`;
}

/** "1% low is 12% lower since the graphics driver changed." Only when it happened, never why. */
export function shiftText(s: Shift): string {
  const pct = Math.round(Math.abs((s.after - s.before) / s.before) * 100);
  // "Windows" is a name; the rest are ordinary words.
  const what = s.what.map((w) => (w === "Windows" ? w : `the ${w.toLowerCase()}`));
  return `${s.metric} is ${pct}% ${s.after < s.before ? "lower" : "higher"} since ${listOf(what)} changed.`;
}

/** "80 → 70 FPS, the middle of 3 sessions before and 4 after." */
export function shiftDetail(s: Shift): string {
  return `${fps(s.before)} → ${fps(s.after)} FPS, the middle of ${plural(s.sessionsBefore, "session")} before and ${s.sessionsAfter} after.`;
}

/** Why no culprit is listed. */
export function noCulprits(i: GameInsights): string {
  const need = "FrameCulprit has to see what's busy when nothing stutters too, and it does so since version 1.4.0.";
  if (i.checkedSessions === 0) return `Two more sessions of this game are needed to tell. ${need}`;
  if (i.checkedSessions === 1) return `One more session of this game is needed to tell. ${need}`;
  return `No app stands out in the last ${i.checkedSessions} sessions.`;
}
