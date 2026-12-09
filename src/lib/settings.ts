import type { Settings } from "../bindings/Settings";
import { saveSettings } from "./backend";
import { createSettingsSync } from "./settingsSync";
import { useStore } from "./store";
import { toast } from "./toast";

/** The one path settings take between the window and the backend. */
export const settingsSync = createSettingsSync<Settings>({
  save: saveSettings,
  show: (settings) => useStore.setState({ settings }),
  fail: (message) => toast.error(`That setting wasn't saved. ${message}`),
});

/** Changes some settings: shown at once, saved in the background, put back if the save fails. */
export function updateSettings(patch: Partial<Settings>): void {
  const current = useStore.getState().settings;
  // Before the real settings arrive there is nothing to build on; the sync refuses and says so.
  if (!current) {
    settingsSync.change(patch as Settings);
    return;
  }
  settingsSync.change({ ...current, ...patch });
}

/** Settings the backend returned from another command (tuning, a granted permission). */
export function settingsFromBackend(settings: Settings | null): void {
  if (settings) settingsSync.loaded(settings);
}
