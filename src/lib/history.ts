import type { SessionReport } from "../bindings/SessionReport";

export type Kind = "all" | "session" | "benchmark";

/** Picks or unpicks a run for an A/B comparison. Only two can be picked; a third replaces the oldest pick. */
export function togglePick(picked: number[], id: number): number[] {
  return picked.includes(id) ? picked.filter((x) => x !== id) : [...picked, id].slice(-2);
}

/** Drops picks for runs that are gone (deleted from their report, or no longer in the list). */
export function prunePicked(picked: number[], sessions: SessionReport[]): number[] {
  const kept = picked.filter((id) => sessions.some((s) => s.id === id));
  return kept.length === picked.length ? picked : kept;
}

/** The two picked runs as [this run, compared with]: the newer one first. `null` unless both still exist. */
export function comparePair(picked: number[], sessions: SessionReport[]): [SessionReport, SessionReport] | null {
  if (picked.length !== 2 || picked[0] === picked[1]) return null;
  const a = sessions.find((s) => s.id === picked[0]);
  const b = sessions.find((s) => s.id === picked[1]);
  if (!a || !b) return null;
  return a.startedMs >= b.startedMs ? [a, b] : [b, a];
}

/** The games that have saved runs, in the order they first appear (newest run first). */
export function gamesIn(sessions: SessionReport[]): { exe: string; name: string }[] {
  return [...new Map(sessions.map((s) => [s.gameExe, s.gameName])).entries()].map(([exe, name]) => ({ exe, name }));
}

/** The runs to list for the chosen game and kind. A game filter for a game with no runs left shows everything. */
export function filterSessions(sessions: SessionReport[], game: string, kind: Kind): SessionReport[] {
  const known = game !== "" && sessions.some((s) => s.gameExe === game);
  return sessions.filter((s) => (!known || s.gameExe === game) && (kind === "all" || s.kind === kind));
}
