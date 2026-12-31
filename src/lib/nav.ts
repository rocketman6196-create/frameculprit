// The window's pages and the Settings page's sections. Navigation is a value in the store, not a router: there
// are seven pages and no addresses to share.

export type Page = "live" | "background" | "history" | "tuning" | "check" | "recording" | "settings";

export const PAGES: { id: Page; label: string; title: string; about: string }[] = [
  { id: "live", label: "Live", title: "Live", about: "Frame rate, temperatures and what is holding the game back, right now." },
  { id: "background", label: "Background", title: "Background", about: "What else is using your PC: apps, the network and the drives." },
  { id: "history", label: "History", title: "History", about: "A report for every game session, what they show together, and your recordings and replay clips." },
  { id: "tuning", label: "Tuning", title: "Tuning", about: "Fan curves, and your graphics card's power limit and clock offsets." },
  { id: "check", label: "PC check", title: "PC check", about: "Settings outside your games that cost frame rate or smoothness." },
  { id: "recording", label: "Recording", title: "Recording", about: "Record your game, save instant replays, and choose how clips are made." },
  { id: "settings", label: "Settings", title: "Settings", about: "How FrameCulprit looks and behaves." },
];

export type SettingsSection = "general" | "hardware" | "overlay" | "alerts" | "games" | "about";

export const SETTINGS_SECTIONS: { id: SettingsSection; label: string }[] = [
  { id: "general", label: "General" },
  { id: "hardware", label: "Hardware" },
  { id: "overlay", label: "Overlay" },
  { id: "alerts", label: "Alerts" },
  { id: "games", label: "Games" },
  { id: "about", label: "About" },
];

export function pageInfo(page: Page) {
  // Every page is in the list, so the fallback is never used.
  return PAGES.find((p) => p.id === page) ?? PAGES[0]!;
}

type Keys = { key: string; ctrlKey: boolean; altKey: boolean; shiftKey: boolean; metaKey: boolean };

/** Ctrl+1 to Ctrl+7 open the pages in menu order. Anything else, including Ctrl+Shift+1, is not ours. */
export function pageForShortcut(e: Keys): Page | null {
  if (!e.ctrlKey || e.altKey || e.shiftKey || e.metaKey) return null;
  const n = Number(e.key);
  if (!Number.isInteger(n) || n < 1 || n > PAGES.length) return null;
  return PAGES[n - 1]?.id ?? null;
}

/** The shortcut shown next to a page in the menu. */
export function shortcutFor(page: Page): string {
  return `Ctrl+${PAGES.findIndex((p) => p.id === page) + 1}`;
}

/**
 * Which item an arrow key moves to in a row or column of choices (a segmented control, the Settings sections).
 * Wraps at the ends; Home and End jump. `null` for any other key.
 */
export function nextIndex(key: string, current: number, count: number): number | null {
  if (count <= 0) return null;
  switch (key) {
    case "ArrowRight":
    case "ArrowDown":
      return (current + 1) % count;
    case "ArrowLeft":
    case "ArrowUp":
      return (current - 1 + count) % count;
    case "Home":
      return 0;
    case "End":
      return count - 1;
    default:
      return null;
  }
}
