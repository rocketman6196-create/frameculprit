import { availableLinks, loadSettings, logUiError, runSetupCheck, subscribeFrames, subscribeSettings, subscribeTelemetry, takeNotices } from "./backend";
import { errorText } from "./errors";
import { pushFrames, resetFrames } from "./frames";
import { settingsSync } from "./settings";
import { useStore } from "./store";
import { toast } from "./toast";

let attempt = 0;
let stopAll: (() => void) | null = null;

/** Runs the PC check and keeps the result for the menu's badge and the PC check page. */
export function refreshSetup(): Promise<void> {
  return runSetupCheck()
    .then((setup) => useStore.setState({ setup, setupError: null }))
    .catch((e) => useStore.setState({ setupError: errorText(e) }));
}

/**
 * Starts the window: the real settings first, then the live data. Until that has worked the window shows a
 * start-up screen and nothing can be saved, so a failed start can never write defaults over the user's settings.
 * Safe to call again (Retry).
 *
 * There is no time limit on purpose: WebView2 suspends a minimised window, and FrameCulprit starts minimised with
 * Windows, so a slow start is not a failed one.
 */
export async function boot(): Promise<void> {
  const mine = ++attempt;
  shutdownQuietly();
  settingsSync.reset();
  useStore.setState({ boot: { status: "loading" }, settings: null });

  const stops: (() => void)[] = [];
  try {
    const settings = await loadSettings();
    if (mine !== attempt) return;
    // Before the listener below, so a change the backend reports is never replaced by this older copy.
    settingsSync.loaded(settings);
    stops.push(await subscribeSettings((s) => settingsSync.loaded(s)));
    stops.push(
      await subscribeTelemetry((s) => {
        // A new game (or none) starts the graph over.
        const prev = useStore.getState().snapshot;
        if (prev?.game?.pid !== s.game?.pid) resetFrames();
        useStore.getState().setSnapshot(s);
      }),
    );
    stops.push(await subscribeFrames(pushFrames));
    if (mine !== attempt) {
      stops.forEach((stop) => stop());
      return;
    }
    stopAll = () => stops.forEach((stop) => stop());
    useStore.setState({ boot: { status: "ready" } });
  } catch (e) {
    stops.forEach((stop) => stop());
    if (mine !== attempt) return;
    const error = errorText(e);
    logUiError(`start-up failed: ${error}`);
    useStore.setState({ boot: { status: "failed", error } });
    return;
  }

  // The rest can fail without stopping the window from working.
  takeNotices()
    .then((notices) => notices.forEach((n) => toast.warn(n, { sticky: true })))
    .catch(() => {});
  availableLinks()
    .then((links) => mine === attempt && useStore.setState({ links }))
    .catch(() => {});
  // One PC check at start, for the menu's badge. It only reads settings and takes about 50 ms.
  void refreshSetup();
}

function shutdownQuietly() {
  stopAll?.();
  stopAll = null;
}

/** Stops the live data (the window is going away, or start-up is about to run again). */
export function shutdown(): void {
  attempt += 1;
  shutdownQuietly();
}
