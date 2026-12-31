import { describe, expect, it } from "vitest";
import { appInProfile, emptyProfile, profileToEdit, withApp } from "./profile";

const std = { ...emptyProfile("*"), closeApps: ["Spotify.exe"], powerPlan: "guid", fpsCap: 141, driverCap: true };

describe("profileToEdit", () => {
  it("starts a game without its own profile from a copy of Default", () => {
    expect(profileToEdit([std], "cs2.exe")).toEqual({ ...std, gameExe: "cs2.exe", driverCap: false });
    expect(profileToEdit([], "cs2.exe")).toEqual(emptyProfile("cs2.exe"));
  });
  it("leaves a game's own profile alone", () => {
    const own = { ...emptyProfile("cs2.exe"), lowerPriority: ["a.exe"] };
    expect(profileToEdit([std, own], "cs2.exe")).toBe(own);
    expect(profileToEdit([own], "*")).toEqual(emptyProfile("*"));
  });
});

describe("withApp", () => {
  const p = emptyProfile("cs2.exe");
  it("adds an app once, whatever its case", () => {
    const lower = withApp(p, "msedge.exe", "lower");
    expect(lower.lowerPriority).toEqual(["msedge.exe"]);
    expect(withApp(lower, "MSEDGE.EXE", "lower")).toBe(lower);
    expect(appInProfile(lower, "MsEdge.exe")).toBe("lower");
  });
  it("moves an app from lowered to closed, and never back", () => {
    const closed = withApp(withApp(p, "msedge.exe", "lower"), "msedge.exe", "close");
    expect(closed).toMatchObject({ lowerPriority: [], closeUntilEnd: ["msedge.exe"] });
    expect(withApp(closed, "msedge.exe", "lower")).toBe(closed);
    expect(withApp({ ...p, closeApps: ["a.exe"] }, "a.exe", "close").closeUntilEnd).toEqual([]);
  });
  it("doesn't change the stored profile", () => {
    withApp(p, "a.exe", "close");
    expect(p.closeUntilEnd).toEqual([]);
  });
});
