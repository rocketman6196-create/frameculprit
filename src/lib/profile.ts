import type { Profile } from "../bindings/Profile";

/** The key of the profile for games without their own. */
export const DEFAULT = "*";

export function emptyProfile(gameExe: string): Profile {
  return { gameExe, closeApps: [], closeUntilEnd: [], lowerPriority: [], powerPlan: null, overlayPreset: null, fpsCap: null, driverCap: false, fanSet: null };
}

/**
 * The profile to edit for a game: its own, or a copy of Default, which is what applies to it until now. Starting from
 * an empty one would drop the Default settings for that game as soon as it's saved. The cap in the graphics driver is
 * set per game, so that isn't copied.
 */
export function profileToEdit(profiles: Profile[], gameExe: string): Profile {
  const own = profiles.find((p) => p.gameExe === gameExe);
  if (own) return own;
  const base = profiles.find((p) => p.gameExe === DEFAULT);
  return base ? { ...base, gameExe, driverCap: false } : emptyProfile(gameExe);
}

/** What a profile can do about an app. */
export type AppAction = "lower" | "close";

const has = (list: string[], app: string) => list.some((a) => a.toLowerCase() === app.toLowerCase());
const without = (list: string[], app: string) => list.filter((a) => a.toLowerCase() !== app.toLowerCase());

/** What a profile already does about an app. */
export function appInProfile(p: Profile, app: string): AppAction | null {
  if (has(p.closeApps, app) || has(p.closeUntilEnd, app)) return "close";
  return has(p.lowerPriority, app) ? "lower" : null;
}

/** The profile with an app added. An app that gets closed isn't also lowered. */
export function withApp(p: Profile, app: string, action: AppAction): Profile {
  const now = appInProfile(p, app);
  if (now === action || now === "close") return p;
  if (action === "lower") return { ...p, lowerPriority: [...p.lowerPriority, app] };
  return { ...p, lowerPriority: without(p.lowerPriority, app), closeUntilEnd: [...p.closeUntilEnd, app] };
}
