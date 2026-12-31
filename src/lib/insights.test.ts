import { describe, expect, it } from "vitest";
import type { Culprit } from "../bindings/Culprit";
import type { GameInsights } from "../bindings/GameInsights";
import { chanceText, culpritCount, listOf, noCulprits, shiftDetail, shiftText } from "./insights";

const edge: Culprit = { name: "msedge.exe", stutters: 18, sessions: 4, byChance: 2.6, blocked: null };
const shift = { id: 1, what: ["Graphics driver"], metric: "1% low", before: 80, after: 70.4, sessionsBefore: 3, sessionsAfter: 4 };

describe("insight texts", () => {
  it("says how often an app turned up, and what chance gives", () => {
    expect(culpritCount(edge, 10)).toBe("18 stutters in 4 of 10 sessions");
    expect(chanceText(edge)).toBe("By chance it would be about 3.");
    expect(chanceText({ ...edge, byChance: 0.2 })).toBe("By chance it would be hardly any.");
  });
  it("says since when, never why", () => {
    expect(shiftText(shift)).toBe("1% low is 12% lower since the graphics driver changed.");
    expect(shiftText({ ...shift, after: 100, what: ["Windows", "Game version"] })).toBe("1% low is 25% higher since Windows and the game version changed.");
    expect(shiftDetail(shift)).toBe("80 → 70 FPS, the middle of 3 sessions before and 4 after.");
  });
  it("says why nothing is listed", () => {
    const i: GameInsights = { trend: [], shifts: [], checkedSessions: 0, culprits: [], loading: null, usuallyBusy: [] };
    expect(noCulprits(i)).toMatch(/^Two more sessions/);
    expect(noCulprits({ ...i, checkedSessions: 1 })).toMatch(/^One more session of/);
    expect(noCulprits({ ...i, checkedSessions: 7 })).toBe("No app stands out in the last 7 sessions.");
  });
  it("joins names", () => {
    expect([listOf([]), listOf(["a"]), listOf(["a", "b"]), listOf(["a", "b", "c"])]).toEqual(["", "a", "a and b", "a, b and c"]);
  });
});
