// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { DlssResult } from "../bindings/DlssResult";
import type { DlssStatus } from "../bindings/DlssStatus";
import type { FramesView } from "../bindings/FramesView";
import { dlssCancel, dlssMeasure } from "../lib/backend";
import { DlssCard } from "./DlssCard";

vi.mock(import("../lib/backend"), async (importOriginal) => ({
  ...(await importOriginal()),
  dlssMeasure: vi.fn(() => Promise.resolve()),
  dlssCancel: vi.fn(() => Promise.resolve()),
}));

const capturing = { state: "capturing" } as FramesView;

const result = (patch: Partial<DlssResult>): DlssResult => ({
  mode: "off",
  measuredMs: Date.now(),
  seconds: 30,
  fps: 40,
  renderedFps: null,
  low1Fps: 30,
  doubt: null,
  ...patch,
});

const status = (patch: Partial<DlssStatus> = {}): DlssStatus => ({
  gameExe: "game.exe",
  gameName: "Game",
  results: [],
  measuring: null,
  message: null,
  ...patch,
});

const row = (name: string) => screen.getByText(name).closest("tr")!;

describe("DlssCard", () => {
  beforeEach(() => vi.clearAllMocks());
  afterEach(cleanup);

  it("measures the row whose button is pressed", () => {
    render(<DlssCard dlss={status()} frames={capturing} playing />);
    fireEvent.click(screen.getByRole("button", { name: "Measure With DLSS" }));
    expect(dlssMeasure).toHaveBeenCalledWith("on");
  });

  it("shows each result with its rendered FPS and gain", () => {
    const results = [result({}), result({ mode: "on", fps: 66 }), result({ mode: "frameGen", fps: 110, renderedFps: 56 })];
    render(<DlssCard dlss={status({ results })} frames={capturing} playing />);
    expect(within(row("With DLSS")).getByText("+65%")).toBeTruthy();
    const fg = within(row("DLSS + Frame Generation"));
    expect(fg.getByText("110")).toBeTruthy();
    expect(fg.getByText("56")).toBeTruthy();
    expect(fg.getByText("+175%")).toBeTruthy();
  });

  it("warns when a result doesn't fit its row", () => {
    render(<DlssCard dlss={status({ results: [result({ doubt: "generatedFrames" })] })} frames={capturing} playing />);
    expect(within(row("Without DLSS")).getByText(/turn Frame Generation off/)).toBeTruthy();
  });

  it("counts down and can be cancelled; other rows wait", () => {
    const measuring = { mode: "on" as const, countdown: true, leftS: 3.4 };
    render(<DlssCard dlss={status({ measuring })} frames={capturing} playing />);
    expect(screen.getByRole("status").textContent).toContain("4");
    expect(screen.getByRole("button", { name: "Measure Without DLSS" })).toHaveProperty("disabled", true);
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(dlssCancel).toHaveBeenCalled();
  });

  it("can't measure without a game or frame timing", () => {
    const { rerender } = render(<DlssCard dlss={status()} frames={null} playing={false} />);
    expect(screen.getByRole("button", { name: "Measure With DLSS" })).toHaveProperty("disabled", true);
    rerender(<DlssCard dlss={status()} frames={{ state: "needsPermission" } as FramesView} playing />);
    expect(screen.getByText(/needs frame timing/)).toBeTruthy();
  });
});
