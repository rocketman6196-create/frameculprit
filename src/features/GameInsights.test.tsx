// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { GameInsights } from "../bindings/GameInsights";
import type { SessionReport } from "../bindings/SessionReport";
import { gameInsights, getProfiles, listSessions } from "../lib/backend";
import { emptyProfile } from "../lib/profile";
import { useStore } from "../lib/store";
import { GamesView } from "./GameInsights";

vi.mock(import("../lib/backend"), async (importOriginal) => ({
  ...(await importOriginal()),
  gameInsights: vi.fn(),
  getProfiles: vi.fn(),
  listSessions: vi.fn(),
}));

const run = (id: number, gameExe: string, gameName: string) => ({ id, gameExe, gameName, kind: "session" }) as SessionReport;
const NONE: GameInsights = { trend: [], shifts: [], checkedSessions: 0, culprits: [], loading: null, usuallyBusy: [] };
const FULL: GameInsights = {
  ...NONE,
  checkedSessions: 10,
  culprits: [
    { name: "msedge.exe", stutters: 18, sessions: 4, byChance: 2, blocked: null },
    { name: "chrome.exe", stutters: 9, sessions: 3, byChance: 1, blocked: null },
    { name: "nvcontainer.exe", stutters: 7, sessions: 3, byChance: 0, blocked: "windows" },
  ],
  trend: [
    { id: 11, startedMs: 1e12, fps: 100, low1Fps: 80, changes: [] },
    { id: 12, startedMs: 1.001e12, fps: 98, low1Fps: null, changes: ["Graphics driver: 1 → 2"] },
  ],
};

async function show(i: GameInsights) {
  vi.mocked(gameInsights).mockResolvedValue(i);
  await act(async () => void render(<GamesView />));
}
const row = (app: string) => within(screen.getByText(app).closest("li")!);

describe("GamesView", () => {
  beforeEach(() => {
    vi.mocked(listSessions).mockReset().mockResolvedValue([run(3, "cs2.exe", "Counter-Strike 2"), run(2, "r5apex.exe", "Apex Legends")]);
    vi.mocked(getProfiles).mockReset().mockResolvedValue([{ ...emptyProfile("cs2.exe"), lowerPriority: ["chrome.exe"] }]);
    vi.mocked(gameInsights).mockReset();
    useStore.setState({ profileFor: null, profileEdit: null, reportId: null, snapshot: null });
  });
  afterEach(cleanup);

  it("opens on the game played last and switches to another", async () => {
    await show(NONE);
    expect(gameInsights).toHaveBeenLastCalledWith("cs2.exe");
    expect(screen.getByText(/^Two more sessions/)).toBeTruthy();
    await act(async () => void fireEvent.change(screen.getByRole("combobox", { name: "Game" }), { target: { value: "r5apex.exe" } }));
    expect(gameInsights).toHaveBeenLastCalledWith("r5apex.exe");
  });

  it("hands a culprit to the profile editor without saving anything", async () => {
    await show(FULL);
    expect(row("msedge.exe").getByText(/18 stutters in 4 of 10 sessions/)).toBeTruthy();
    fireEvent.click(row("msedge.exe").getByRole("button", { name: "Lower its priority" }));
    expect(useStore.getState()).toMatchObject({ profileFor: "cs2.exe", profileEdit: { gameName: "Counter-Strike 2", app: "msedge.exe", action: "lower" } });
  });

  it("offers only what a profile can still do", async () => {
    await show(FULL);
    expect(row("chrome.exe").queryByRole("button", { name: "Lower its priority" })).toBeNull();
    expect(row("chrome.exe").getByRole("button", { name: "Close it while I play" })).toBeTruthy();
    expect(row("nvcontainer.exe").queryByRole("button")).toBeNull();
  });

  it("reads the graph with the keyboard and opens a session's report", async () => {
    await show(FULL);
    const plot = screen.getByRole("slider", { name: "Session" });
    fireEvent.keyDown(plot, { key: "ArrowRight" });
    expect(plot.getAttribute("aria-valuetext")).toContain("98 FPS, Graphics driver: 1 → 2");
    fireEvent.keyDown(plot, { key: "ArrowLeft" });
    expect(plot.getAttribute("aria-valuetext")).toContain("100 FPS, 1% low 80");
    fireEvent.keyDown(plot, { key: "Enter" });
    expect(useStore.getState().reportId).toBe(11);
  });

  it("says why nothing could be read, and tries again", async () => {
    vi.mocked(gameInsights).mockRejectedValueOnce(new Error("database is locked"));
    await act(async () => void render(<GamesView />));
    expect(screen.getByRole("alert").textContent).toContain("database is locked");
    vi.mocked(gameInsights).mockResolvedValue(NONE);
    await act(async () => void fireEvent.click(screen.getByRole("button", { name: "Try again" })));
    expect(screen.getByText(/^Two more sessions/)).toBeTruthy();
  });
});
