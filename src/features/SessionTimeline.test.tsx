// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { Timeline } from "../bindings/Timeline";
import { sessionTimeline } from "../lib/backend";
import { SessionTimeline } from "./SessionTimeline";

vi.mock(import("../lib/backend"), async (importOriginal) => ({ ...(await importOriginal()), sessionTimeline: vi.fn() }));

const TIMELINE: Timeline = {
  stepS: 2,
  fps: [60, 58, null, 61],
  worstMs: [17, 90, null, 17],
  cpuC: [null, null, null, null],
  gpuC: [60, 62, 62, 63],
  cpuPct: [30, 31, 80, 30],
  gpuPct: [97, 98, 10, 97],
  vramMb: [null, null, null, null],
  ramMb: [8192, 8192, 8192, 8192],
  stutters: [{ atS: 3.1, ms: 90, kind: "gpuFrame", process: null }],
};

async function show(t: Timeline | null, stutters = 1) {
  vi.mocked(sessionTimeline).mockResolvedValue(t);
  await act(async () => void render(<SessionTimeline id={1} stutters={stutters} unit="c" />));
}

const slider = () => screen.getByRole("slider", { name: "Moment in the session" });

describe("SessionTimeline", () => {
  afterEach(cleanup);

  it("says why an older session has no graph", async () => {
    await show(null);
    expect(screen.getByText(/saved since version 1.4.0/)).toBeTruthy();
    expect(screen.queryByRole("slider")).toBeNull();
  });

  it("walks through the session with the keyboard", async () => {
    await show(TIMELINE);
    fireEvent.keyDown(slider(), { key: "Home" });
    fireEvent.keyDown(slider(), { key: "ArrowRight" });
    const text = slider().getAttribute("aria-valuetext");
    expect(text).toContain("0:02, FPS 58, slowest frame 90 ms");
    expect(text).toContain("Stutter of 90 ms at 0:03: The GPU took longer");
    // The loading screen: no frame rate, but the rest is there.
    fireEvent.keyDown(slider(), { key: "End" });
    fireEvent.keyDown(slider(), { key: "ArrowLeft" });
    expect(slider().getAttribute("aria-valuetext")).not.toContain("FPS");
    fireEvent.keyDown(slider(), { key: "End" });
    fireEvent.keyDown(slider(), { key: "ArrowRight" });
    expect(slider().getAttribute("aria-valuenow")).toBe("3");
  });

  it("leaves out a graph it has no data for, and says when only some stutters are marked", async () => {
    await show({ ...TIMELINE, fps: [null, null, null, null], worstMs: [null, null, null, null], stutters: [] });
    expect(screen.queryByText("FPS")).toBeNull();
    expect(screen.getByText("Load, %")).toBeTruthy();
    cleanup();
    await show(TIMELINE, 2500);
    expect(screen.getByText(/the 1 longest stutters/)).toBeTruthy();
  });

  it("says when it couldn't be read", async () => {
    vi.mocked(sessionTimeline).mockRejectedValue(new Error("database is locked"));
    await act(async () => void render(<SessionTimeline id={1} stutters={0} unit="c" />));
    expect(screen.getByRole("alert").textContent).toContain("database is locked");
  });
});
