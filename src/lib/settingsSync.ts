import { errorText } from "./errors";

type Deps<T> = {
  /** Sends the settings to the backend; resolves with what it stored. */
  save: (next: T) => Promise<T>;
  /** Puts settings on screen. */
  show: (settings: T) => void;
  /** Tells the user a save didn't happen. */
  fail: (message: string) => void;
};

export const NOT_LOADED = "The settings haven't loaded yet, so nothing was changed.";

/**
 * Saves settings without ever losing a change or writing an old one over a new one:
 * - a change shows at once and is saved in the background;
 * - only one save runs at a time; changes made meanwhile wait, and only the latest of them is sent;
 * - when a save fails the screen goes back to what the backend really has;
 * - nothing can be saved before the real settings have loaded.
 */
export function createSettingsSync<T>(deps: Deps<T>) {
  /** What the backend last confirmed. */
  let confirmed: T | null = null;
  let saving = false;
  let waiting: T | null = null;

  async function drain(first: T) {
    saving = true;
    let next: T | null = first;
    while (next != null) {
      try {
        const stored = await deps.save(next);
        confirmed = stored;
        // A newer change is already on screen; showing this answer would flicker it away.
        if (waiting == null) deps.show(stored);
      } catch (e) {
        if (waiting == null && confirmed != null) deps.show(confirmed);
        deps.fail(errorText(e));
      }
      next = waiting;
      waiting = null;
    }
    saving = false;
  }

  return {
    /** Settings that came from the backend: at start-up, or a change it made by itself. */
    loaded(settings: T) {
      confirmed = settings;
      // While a save is on its way its answer is newer than this, and what's on screen is newer still.
      if (!saving) deps.show(settings);
    },

    /** A change the user made. Returns whether it was accepted. */
    change(next: T): boolean {
      if (confirmed == null) {
        deps.fail(NOT_LOADED);
        return false;
      }
      deps.show(next);
      if (saving) waiting = next;
      else void drain(next);
      return true;
    },

    /** Forgets everything, for a restart of the window's start-up. */
    reset() {
      confirmed = null;
      waiting = null;
    },

    isSaving: () => saving,
  };
}
