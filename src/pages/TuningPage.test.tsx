// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Settings } from "../bindings/Settings";
import type { Snapshot } from "../bindings/Snapshot";
import type { TuningStatus } from "../bindings/TuningStatus";
import { tuningApply } from "../lib/backend";
import { useStore } from "../lib/store";
import { TuningPage } from "./TuningPage";

// Outside Tauri the real module answers from mock data; these calls are watched instead.
vi.mock(import("../lib/backend"), async (importOriginal) => ({
  ...(await importOriginal()),
  tuningApply: vi.fn(() => Promise.resolve()),
  tuningReset: vi.fn(() => Promise.resolve(null)),
  tuningOptions: vi.fn(() => Promise.resolve(null)),
  tuningDeleteSet: vi.fn(() => Promise.resolve(null)),
  tuningDismissNotice: vi.fn(() => Promise.resolve()),
  relaunchAsAdmin: vi.fn(() => Promise.resolve()),
}));

const STOCK = { powerLimitW: null, coreOffsetMhz: 0, memOffsetMhz: 0 };
const TRIED = { ...STOCK, coreOffsetMhz: 100 };

/** A graphics card that can be tuned, no fans, nothing applied. */
function status(patch: Partial<TuningStatus> = {}): TuningStatus {
  return {
    state: "ready",
    message: null,
    notice: null,
    error: null,
    enabled: true,
    applyAtStart: false,
    proven: false,
    fanSets: [{ name: "My fans", fans: [] }],
    defaultSet: "My fans",
    gpu: {
      name: "Test GPU",
      caps: { powerMinW: 100, powerMaxW: 170, powerDefaultW: 170, offsets: true, coreMinMhz: -1000, coreMaxMhz: 1000, memMinMhz: -2000, memMaxMhz: 6000 },
      powerLimitW: 170,
      coreOffsetMhz: 0,
      memOffsetMhz: 0,
    },
    vendorNote: null,
    fans: [],
    appliedGpu: STOCK,
    fansOn: false,
    fanSet: "My fans",
    fanSetFromProfile: false,
    trialSet: null,
    cpuC: 50,
    gpuC: 60,
    gpuHotspotC: 70,
    keepS: null,
    custom: false,
    ...patch,
  };
}

const show = (tuning: TuningStatus) => act(() => useStore.setState({ snapshot: { tuning } as unknown as Snapshot }));
const applyBar = () => screen.queryByRole("region", { name: "Unapplied changes" });
const coreSlider = () => screen.getByLabelText("Core clock offset") as HTMLInputElement;

async function applyCoreOffset() {
  fireEvent.change(coreSlider(), { target: { value: "100" } });
  await act(async () => fireEvent.click(screen.getByRole("button", { name: "Apply" })));
}

describe("TuningPage", () => {
  beforeEach(() => {
    vi.mocked(tuningApply).mockReset().mockResolvedValue(undefined);
    useStore.setState({ settings: { tempUnit: "c" } as Settings, snapshot: null });
  });
  afterEach(cleanup);

  it("waits for the first readings", () => {
    render(<TuningPage />);
    expect(screen.getByRole("status", { name: "Waiting for the first readings…" })).toBeTruthy();
  });

  it("offers Apply only once something changed, and Discard drops the change", () => {
    show(status());
    render(<TuningPage />);
    expect(applyBar()).toBeNull();
    fireEvent.change(coreSlider(), { target: { value: "100" } });
    expect(applyBar()).not.toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Discard" }));
    expect(applyBar()).toBeNull();
    expect(coreSlider().value).toBe("0");
  });

  it("applies the edited values and leaves the rest to the keep countdown", async () => {
    show(status());
    render(<TuningPage />);
    await applyCoreOffset();
    expect(tuningApply).toHaveBeenCalledWith(TRIED, false, { name: "My fans", fans: [] });
    expect(applyBar()).toBeNull();
  });

  it("brings a change back to adjust when it was reverted instead of kept", async () => {
    show(status());
    render(<TuningPage />);
    await applyCoreOffset();
    show(status({ appliedGpu: TRIED, custom: true, keepS: 15 }));
    // Not kept: the countdown ends and the previous settings are back.
    show(status({ keepS: null }));
    expect(applyBar()).not.toBeNull();
    expect(coreSlider().value).toBe("100");
  });

  it("shows nothing to apply after a change was kept", async () => {
    show(status());
    render(<TuningPage />);
    await applyCoreOffset();
    show(status({ appliedGpu: TRIED, custom: true, keepS: 15 }));
    show(status({ appliedGpu: TRIED, custom: true, keepS: null }));
    expect(applyBar()).toBeNull();
    expect(screen.getByText("Custom")).toBeTruthy();
  });

  it("says why Apply failed and keeps the change to try again", async () => {
    vi.mocked(tuningApply).mockRejectedValue(new Error("Tuning needs FrameCulprit running as administrator."));
    show(status());
    render(<TuningPage />);
    await applyCoreOffset();
    expect(screen.getByRole("alert").textContent).toContain("needs FrameCulprit running as administrator");
    expect(applyBar()).not.toBeNull();
  });

  it("can't apply while the helper isn't ready", () => {
    show(status({ state: "needsAdmin" }));
    render(<TuningPage />);
    expect(screen.getByText("Needs administrator.")).toBeTruthy();
    expect(coreSlider().disabled).toBe(true);
  });
});
