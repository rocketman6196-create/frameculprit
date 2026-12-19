import { describe, expect, it } from "vitest";
import { NOT_LOADED, createSettingsSync } from "./settingsSync";

type S = { a: number; b: number };

/** A backend whose saves finish only when the test says so. */
function harness() {
  const pending: { value: S; resolve: (s: S) => void; reject: (e: unknown) => void }[] = [];
  const shown: S[] = [];
  const failures: string[] = [];
  const sync = createSettingsSync<S>({
    save: (value) => new Promise<S>((resolve, reject) => pending.push({ value, resolve, reject })),
    show: (s) => shown.push(s),
    fail: (m) => failures.push(m),
  });
  const settle = () => new Promise((r) => setTimeout(r, 0));
  return { sync, pending, shown, failures, settle, screen: () => shown[shown.length - 1] };
}

describe("settings sync", () => {
  it("refuses to save before the real settings have loaded", () => {
    const h = harness();
    expect(h.sync.change({ a: 1, b: 1 })).toBe(false);
    expect(h.pending).toHaveLength(0);
    expect(h.shown).toHaveLength(0);
    expect(h.failures).toEqual([NOT_LOADED]);
  });

  it("shows a change at once and then what the backend stored", async () => {
    const h = harness();
    h.sync.loaded({ a: 0, b: 0 });
    h.sync.change({ a: 1, b: 0 });
    expect(h.screen()).toEqual({ a: 1, b: 0 });
    // The backend may adjust a value (a clamped number, say).
    h.pending[0]!.resolve({ a: 1, b: 9 });
    await h.settle();
    expect(h.screen()).toEqual({ a: 1, b: 9 });
    expect(h.sync.isSaving()).toBe(false);
  });

  it("runs one save at a time and sends only the latest change that waited", async () => {
    const h = harness();
    h.sync.loaded({ a: 0, b: 0 });
    h.sync.change({ a: 1, b: 0 });
    h.sync.change({ a: 2, b: 0 });
    h.sync.change({ a: 3, b: 0 });
    expect(h.pending).toHaveLength(1);

    h.pending[0]!.resolve({ a: 1, b: 0 });
    await h.settle();
    // The answer to the first save must not put the old value back on screen.
    expect(h.screen()).toEqual({ a: 3, b: 0 });
    expect(h.pending).toHaveLength(2);
    expect(h.pending[1]!.value).toEqual({ a: 3, b: 0 });

    h.pending[1]!.resolve({ a: 3, b: 0 });
    await h.settle();
    expect(h.pending).toHaveLength(2);
    expect(h.screen()).toEqual({ a: 3, b: 0 });
  });

  it("goes back to what the backend has when a save fails", async () => {
    const h = harness();
    h.sync.loaded({ a: 0, b: 0 });
    h.sync.change({ a: 1, b: 0 });
    h.pending[0]!.reject("Access is denied.");
    await h.settle();
    expect(h.screen()).toEqual({ a: 0, b: 0 });
    expect(h.failures).toEqual(["Access is denied."]);
    // And it can save again afterwards.
    h.sync.change({ a: 5, b: 0 });
    expect(h.pending).toHaveLength(2);
  });

  it("retries with the newest change when an earlier save failed", async () => {
    const h = harness();
    h.sync.loaded({ a: 0, b: 0 });
    h.sync.change({ a: 1, b: 0 });
    h.sync.change({ a: 1, b: 2 });
    h.pending[0]!.reject("busy");
    await h.settle();
    expect(h.screen()).toEqual({ a: 1, b: 2 });
    expect(h.pending[1]!.value).toEqual({ a: 1, b: 2 });
  });

  it("keeps the user's change on screen when the backend reports its own change mid-save", async () => {
    const h = harness();
    h.sync.loaded({ a: 0, b: 0 });
    h.sync.change({ a: 1, b: 0 });
    h.sync.loaded({ a: 0, b: 7 });
    expect(h.screen()).toEqual({ a: 1, b: 0 });
    h.pending[0]!.resolve({ a: 1, b: 7 });
    await h.settle();
    expect(h.screen()).toEqual({ a: 1, b: 7 });
  });

  it("shows a change the backend made while nothing is being saved", () => {
    const h = harness();
    h.sync.loaded({ a: 0, b: 0 });
    h.sync.loaded({ a: 0, b: 4 });
    expect(h.screen()).toEqual({ a: 0, b: 4 });
  });
});
