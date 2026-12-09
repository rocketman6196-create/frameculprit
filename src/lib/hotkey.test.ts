import { describe, expect, it } from "vitest";
import { hotkeyFromEvent } from "./hotkey";

const ev = (code: string, mods: Partial<Record<"ctrlKey" | "altKey" | "shiftKey" | "metaKey", boolean>> = {}) => ({
  code,
  ctrlKey: false,
  altKey: false,
  shiftKey: false,
  metaKey: false,
  ...mods,
});

describe("hotkey capture", () => {
  it("builds the backend's spelling from physical keys", () => {
    expect(hotkeyFromEvent(ev("KeyF", { altKey: true }))).toBe("Alt+F");
    expect(hotkeyFromEvent(ev("F9", { ctrlKey: true, shiftKey: true }))).toBe("Ctrl+Shift+F9");
    expect(hotkeyFromEvent(ev("F12"))).toBe("F12");
    expect(hotkeyFromEvent(ev("Digit7", { ctrlKey: true }))).toBe("Ctrl+7");
  });

  it("waits for a usable key", () => {
    expect(hotkeyFromEvent(ev("AltLeft", { altKey: true }))).toBeNull();
    expect(hotkeyFromEvent(ev("KeyF"))).toBeNull();
    expect(hotkeyFromEvent(ev("Space", { altKey: true }))).toBeNull();
    expect(hotkeyFromEvent(ev("KeyF", { metaKey: true }))).toBeNull();
  });
});
