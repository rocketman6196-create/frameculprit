import { create } from "zustand";
import type { Link } from "../bindings/Link";
import type { Settings } from "../bindings/Settings";
import type { SetupReport } from "../bindings/SetupReport";
import type { Snapshot } from "../bindings/Snapshot";
import type { Page, SettingsSection } from "./nav";
import type { AppAction } from "./profile";

type Tooltip = { text: string; rect: DOMRect } | null;

/** Start-up: nothing is shown, and nothing can be saved, until the real settings have arrived. */
export type Boot = { status: "loading" } | { status: "ready" } | { status: "failed"; error: string };

/** An app to put in a game's profile, for the user to check and save. */
export type ProfileEdit = { gameExe: string; gameName: string; app: string; action: AppAction };

type State = {
  boot: Boot;
  snapshot: Snapshot | null;
  /** `null` until the backend's settings load. Never a set of defaults: saving those would overwrite the real file. */
  settings: Settings | null;
  /** FrameCulprit's own pages that have an address. A button for one that isn't listed stays hidden. */
  links: Link[];
  /** The page showing. */
  page: Page;
  /** The section of the Settings page showing. */
  settingsSection: SettingsSection;
  /** Which profile the profile editor shows: a game's process name or "*" for Default; `null` when closed. */
  profileFor: string | null;
  /** What the profile editor was opened to add; `null` when it was just opened. */
  profileEdit: ProfileEdit | null;
  /** The latest PC check; `null` until the first one finishes. */
  setup: SetupReport | null;
  setupError: string | null;
  /** The session report open in the report dialog. */
  reportId: number | null;
  /** A/B: the report the open one is compared with, instead of its previous run. */
  compareWith: number | null;
  /** The last session report the user dismissed from the dashboard. */
  dismissedReport: number | null;
  bannerDismissed: boolean;
  tooltip: Tooltip;
  setSnapshot: (s: Snapshot) => void;
  /** Opens a page; for Settings, optionally at one of its sections. */
  go: (page: Page, section?: SettingsSection) => void;
  setProfileFor: (exe: string | null) => void;
  editProfile: (edit: ProfileEdit) => void;
  setReportId: (id: number | null) => void;
  openCompare: (a: number, b: number) => void;
  dismissReport: (id: number) => void;
  dismissBanner: () => void;
  setTooltip: (t: Tooltip) => void;
};

export const useStore = create<State>((set) => ({
  boot: { status: "loading" },
  snapshot: null,
  settings: null,
  links: [],
  page: "live",
  settingsSection: "general",
  profileFor: null,
  profileEdit: null,
  setup: null,
  setupError: null,
  reportId: null,
  compareWith: null,
  dismissedReport: null,
  bannerDismissed: false,
  tooltip: null,
  setSnapshot: (snapshot) => set({ snapshot }),
  go: (page, section) => set((s) => ({ page, settingsSection: section ?? s.settingsSection, tooltip: null })),
  setProfileFor: (profileFor) => set({ profileFor, profileEdit: null }),
  editProfile: (profileEdit) => set({ profileFor: profileEdit.gameExe, profileEdit }),
  setReportId: (reportId) => set({ reportId, compareWith: null }),
  openCompare: (reportId, compareWith) => set({ reportId, compareWith }),
  dismissReport: (dismissedReport) => set({ dismissedReport }),
  dismissBanner: () => set({ bannerDismissed: true }),
  setTooltip: (tooltip) => set({ tooltip }),
}));

/** The settings, for anything drawn after start-up (the shell shows nothing else until they have loaded). */
export function useSettings(): Settings {
  const settings = useStore((s) => s.settings);
  if (!settings) throw new Error("Settings were read before they loaded.");
  return settings;
}
