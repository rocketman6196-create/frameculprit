import { describe, expect, it } from "vitest";
import type { SessionReport } from "../bindings/SessionReport";
import { comparePair, filterSessions, gamesIn, prunePicked, togglePick } from "./history";

const run = (id: number, startedMs: number, gameExe = "cs2.exe", kind: SessionReport["kind"] = "session") =>
  ({ id, startedMs, gameExe, gameName: gameExe === "cs2.exe" ? "Counter-Strike 2" : "Apex Legends", kind }) as SessionReport;

const runs = [run(3, 300), run(2, 200, "r5apex.exe"), run(1, 100, "cs2.exe", "benchmark")];

describe("togglePick", () => {
  it("picks, unpicks, and keeps only the last two", () => {
    expect(togglePick([], 1)).toEqual([1]);
    expect(togglePick([1], 1)).toEqual([]);
    expect(togglePick([1, 2], 3)).toEqual([2, 3]);
  });
});

describe("prunePicked", () => {
  it("drops a run that was deleted", () => {
    expect(prunePicked([3, 9], runs)).toEqual([3]);
  });

  it("returns the same list when nothing changed, so nothing re-renders", () => {
    const picked = [3, 1];
    expect(prunePicked(picked, runs)).toBe(picked);
  });
});

describe("comparePair", () => {
  it("puts the newer run first whichever was picked first", () => {
    expect(comparePair([1, 3], runs)?.map((s) => s.id)).toEqual([3, 1]);
    expect(comparePair([3, 1], runs)?.map((s) => s.id)).toEqual([3, 1]);
  });

  it("is null until two runs that still exist are picked", () => {
    expect(comparePair([3], runs)).toBeNull();
    expect(comparePair([3, 9], runs)).toBeNull();
    expect(comparePair([3, 3], runs)).toBeNull();
  });
});

describe("filtering", () => {
  it("lists each game once", () => {
    expect(gamesIn(runs)).toEqual([
      { exe: "cs2.exe", name: "Counter-Strike 2" },
      { exe: "r5apex.exe", name: "Apex Legends" },
    ]);
  });

  it("filters by game and kind", () => {
    expect(filterSessions(runs, "cs2.exe", "all").map((s) => s.id)).toEqual([3, 1]);
    expect(filterSessions(runs, "", "benchmark").map((s) => s.id)).toEqual([1]);
  });

  it("shows everything when the chosen game has no runs left", () => {
    expect(filterSessions(runs, "gone.exe", "all")).toHaveLength(3);
  });
});
