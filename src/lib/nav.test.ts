import { describe, expect, it } from "vitest";
import { PAGES, SETTINGS_SECTIONS, nextIndex, pageForShortcut, pageInfo, shortcutFor } from "./nav";

const keys = (key: string, mods: Partial<{ ctrlKey: boolean; altKey: boolean; shiftKey: boolean; metaKey: boolean }> = { ctrlKey: true }) => ({
  key,
  ctrlKey: false,
  altKey: false,
  shiftKey: false,
  metaKey: false,
  ...mods,
});

describe("pages", () => {
  it("have unique ids and a title each", () => {
    expect(new Set(PAGES.map((p) => p.id)).size).toBe(PAGES.length);
    expect(new Set(SETTINGS_SECTIONS.map((s) => s.id)).size).toBe(SETTINGS_SECTIONS.length);
    for (const p of PAGES) expect(pageInfo(p.id).title).toBeTruthy();
  });

  it("open with Ctrl and their number", () => {
    expect(pageForShortcut(keys("1"))).toBe("live");
    expect(pageForShortcut(keys("6"))).toBe("recording");
    expect(pageForShortcut(keys("7"))).toBe("settings");
    expect(shortcutFor("history")).toBe("Ctrl+3");
  });

  it("leave other key combinations alone", () => {
    expect(pageForShortcut(keys("8"))).toBeNull();
    expect(pageForShortcut(keys("0"))).toBeNull();
    expect(pageForShortcut(keys("1", {}))).toBeNull();
    expect(pageForShortcut(keys("1", { ctrlKey: true, shiftKey: true }))).toBeNull();
    expect(pageForShortcut(keys("1", { ctrlKey: true, altKey: true }))).toBeNull();
    expect(pageForShortcut(keys("a"))).toBeNull();
  });
});

describe("nextIndex", () => {
  it("moves with the arrows and wraps", () => {
    expect(nextIndex("ArrowRight", 0, 3)).toBe(1);
    expect(nextIndex("ArrowDown", 2, 3)).toBe(0);
    expect(nextIndex("ArrowLeft", 0, 3)).toBe(2);
    expect(nextIndex("ArrowUp", 1, 3)).toBe(0);
  });

  it("jumps to the ends and ignores other keys", () => {
    expect(nextIndex("Home", 2, 3)).toBe(0);
    expect(nextIndex("End", 0, 3)).toBe(2);
    expect(nextIndex("Enter", 0, 3)).toBeNull();
    expect(nextIndex("ArrowRight", 0, 0)).toBeNull();
  });
});
