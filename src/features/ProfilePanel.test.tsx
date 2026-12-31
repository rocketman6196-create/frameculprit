// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Profile } from "../bindings/Profile";
import { driverCapStatus, getProfiles, saveProfile, setDriverCap } from "../lib/backend";
import { useStore } from "../lib/store";
import { ProfilePanel } from "./ProfilePanel";

// Outside Tauri the real module answers from mock data; these calls are watched instead.
vi.mock(import("../lib/backend"), async (importOriginal) => ({
  ...(await importOriginal()),
  getProfiles: vi.fn(),
  saveProfile: vi.fn(),
  setDriverCap: vi.fn(),
  driverCapStatus: vi.fn(),
  listPowerPlans: vi.fn(() => Promise.resolve([])),
  runningApps: vi.fn(() => Promise.resolve([])),
}));

const GAME = "cs2.exe";

function profile(patch: Partial<Profile> = {}): Profile {
  return {
    gameExe: GAME,
    closeApps: [],
    closeUntilEnd: [],
    lowerPriority: [],
    powerPlan: null,
    overlayPreset: null,
    fpsCap: 141,
    driverCap: false,
    fanSet: null,
    ...patch,
  };
}

/** Opens the panel for the game and waits for the profiles to load. */
async function open() {
  render(<ProfilePanel gameExe={GAME} gameName="Counter-Strike 2" />);
  await act(async () => useStore.setState({ profileFor: GAME }));
}

const driverSwitch = () => screen.getByRole("switch", { name: "Set this cap in the graphics driver" });
const status = () => screen.getByRole("status").textContent;

async function save() {
  await act(async () => fireEvent.click(screen.getByRole("button", { name: "Save profile" })));
}

describe("ProfilePanel", () => {
  beforeEach(() => {
    vi.mocked(getProfiles).mockReset().mockResolvedValue([profile()]);
    vi.mocked(saveProfile).mockReset().mockImplementation((p) => Promise.resolve(p));
    vi.mocked(setDriverCap).mockReset().mockResolvedValue("The driver caps it at 141 FPS.");
    vi.mocked(driverCapStatus).mockReset().mockResolvedValue({ supported: true, current: null, message: null });
    useStore.setState({ profileFor: null, profileEdit: null, snapshot: null });
  });
  afterEach(cleanup);

  it("offers nothing to save when the stored profiles couldn't be read", async () => {
    vi.mocked(getProfiles).mockRejectedValue(new Error("database is locked"));
    await open();
    expect(screen.getByText(/couldn't be loaded/)).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Save profile" })).toBeNull();
  });

  it("writes the cap to the driver only when it changed", async () => {
    await open();
    await act(async () => fireEvent.click(driverSwitch()));
    await save();
    expect(saveProfile).toHaveBeenCalledWith(profile({ driverCap: true }));
    expect(setDriverCap).toHaveBeenCalledWith(GAME, 141);
    expect(status()).toBe("Saved. The driver caps it at 141 FPS.");

    // Saving again with the same cap leaves the driver alone.
    vi.mocked(setDriverCap).mockClear();
    await save();
    expect(setDriverCap).not.toHaveBeenCalled();
    expect(status()).toBe("Saved. It applies the next time the game starts.");
  });

  it("removes the driver's cap when the switch is turned off", async () => {
    vi.mocked(getProfiles).mockResolvedValue([profile({ driverCap: true })]);
    await open();
    await act(async () => fireEvent.click(driverSwitch()));
    await save();
    expect(setDriverCap).toHaveBeenCalledWith(GAME, null);
  });

  it("says the profile was saved even when the driver refused the cap", async () => {
    vi.mocked(setDriverCap).mockRejectedValue(new Error("Windows didn't allow it."));
    await open();
    await act(async () => fireEvent.click(driverSwitch()));
    await save();
    expect(status()).toBe("Saved, but the driver cap wasn't changed: Windows didn't allow it.");
  });

  it("turns the driver cap off when the FPS cap is cleared", async () => {
    vi.mocked(getProfiles).mockResolvedValue([profile({ driverCap: true })]);
    await open();
    const cap = screen.getByLabelText("FPS cap");
    fireEvent.change(cap, { target: { value: "" } });
    fireEvent.blur(cap);
    await save();
    expect(saveProfile).toHaveBeenCalledWith(profile({ fpsCap: null, driverCap: false }));
    expect(setDriverCap).toHaveBeenCalledWith(GAME, null);
  });

  it("fills in a culprit on top of Default, and saves nothing by itself", async () => {
    const std = profile({ gameExe: "*", closeApps: ["Spotify.exe"], fpsCap: null });
    vi.mocked(getProfiles).mockResolvedValue([std]);
    render(<ProfilePanel gameExe={null} gameName={null} />);
    await act(async () => useStore.getState().editProfile({ gameExe: "sample.exe", gameName: "Sample Game", app: "msedge.exe", action: "lower" }));
    expect(screen.getByRole("note").textContent).toContain("msedge.exe is filled in under Lower their priority");
    expect((screen.getByRole("combobox", { name: "Profile" }) as HTMLSelectElement).selectedOptions[0]?.textContent).toBe("Sample Game");
    expect(saveProfile).not.toHaveBeenCalled();
    await save();
    expect(saveProfile).toHaveBeenCalledWith({ ...std, gameExe: "sample.exe", lowerPriority: ["msedge.exe"] });
  });

  it("says why nothing was saved", async () => {
    vi.mocked(saveProfile).mockRejectedValue(new Error("disk full"));
    await open();
    await save();
    expect(status()).toBe("Not saved. disk full");
  });
});
