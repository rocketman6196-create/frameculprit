import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { CloseMode } from "../bindings/CloseMode";
import type { CloseOutcome } from "../bindings/CloseOutcome";
import type { DlssMode } from "../bindings/DlssMode";
import type { DriverCapStatus } from "../bindings/DriverCapStatus";
import type { FanSet } from "../bindings/FanSet";
import type { FrameBatch } from "../bindings/FrameBatch";
import type { GpuTune } from "../bindings/GpuTune";
import type { Link } from "../bindings/Link";
import type { PowerPlan } from "../bindings/PowerPlan";
import type { GameInsights } from "../bindings/GameInsights";
import type { Profile } from "../bindings/Profile";
import type { RecordingFile } from "../bindings/RecordingFile";
import type { SessionReport } from "../bindings/SessionReport";
import type { SessionReportView } from "../bindings/SessionReportView";
import type { Settings } from "../bindings/Settings";
import type { SettingsPage } from "../bindings/SettingsPage";
import type { SetupReport } from "../bindings/SetupReport";
import type { Snapshot } from "../bindings/Snapshot";
import type { Timeline } from "../bindings/Timeline";
import { BackendError, errorText, rateLimiter } from "./errors";
import { toast } from "./toast";

export const inTauri = "__TAURI_INTERNALS__" in window;

const mayLog = rateLimiter();

/** Writes one of the window's own errors to the log file (and the console), so a bug report includes it. */
export function logUiError(message: string): void {
  console.error(message);
  if (!inTauri || !mayLog()) return;
  invoke("log_ui_error", { message }).catch(() => {});
}

type CallOptions = {
  /** The caller shows the failure itself, next to what failed; without this the user gets a toast. */
  quiet?: boolean;
};

/**
 * Runs a backend command. Every failure is written to the log, and shown as a toast unless the caller shows it
 * in place. It still rejects, so a caller can react; one with nothing more to do ends with `.catch(reported)`.
 */
async function call<T>(command: string, args?: Record<string, unknown>, { quiet = false }: CallOptions = {}): Promise<T> {
  try {
    return await invoke<T>(command, args);
  } catch (e) {
    const text = errorText(e);
    logUiError(`${command}: ${text}`);
    if (!quiet) toast.error(text);
    throw new BackendError(command, text, !quiet);
  }
}

const QUIET: CallOptions = { quiet: true };

/** Subscribes to the 1 Hz telemetry stream. Outside Tauri (plain `pnpm dev`) a mock stream is used. */
export async function subscribeTelemetry(onSnapshot: (s: Snapshot) => void): Promise<() => void> {
  if (!inTauri) {
    const { startMock } = await import("./mock");
    return startMock(onSnapshot);
  }
  const first = await call<Snapshot | null>("get_snapshot", undefined, QUIET);
  if (first) onSnapshot(first);
  return listen<Snapshot>("telemetry", (e) => onSnapshot(e.payload));
}

/** Subscribes to new frames for the frame-time graph (about 4 batches a second while capturing). */
export async function subscribeFrames(onBatch: (b: FrameBatch) => void): Promise<() => void> {
  if (!inTauri) {
    const { startMockFrames } = await import("./mock");
    return startMockFrames(onBatch);
  }
  return listen<FrameBatch>("frames", (e) => onBatch(e.payload));
}

/** Changes the backend made to the settings by itself: a tuning change, a permission that was granted. */
export async function subscribeSettings(onSettings: (s: Settings) => void): Promise<() => void> {
  if (!inTauri) return () => {};
  return listen<Settings>("settings", (e) => onSettings(e.payload));
}

/** What went wrong before the window existed (settings that couldn't be read, history that wouldn't open). */
export async function takeNotices(): Promise<string[]> {
  if (!inTauri) return (await import("./mock")).mockNotices();
  return call<string[]>("take_notices", undefined, QUIET);
}

/** One UAC prompt that adds the user to "Performance Log Users"; takes effect after signing in again. */
export async function allowFrameCapture(): Promise<Settings | null> {
  if (!inTauri) return null;
  return call<Settings>("allow_frame_capture");
}

export async function loadSettings(): Promise<Settings> {
  if (!inTauri) return (await import("./mock")).mockLoadSettings();
  return call<Settings>("get_settings", undefined, QUIET);
}

export async function saveSettings(settings: Settings): Promise<Settings> {
  if (!inTauri) return (await import("./mock")).mockSaveSettings(settings);
  return call<Settings>("set_settings", { settings }, QUIET);
}

/** Closes background apps. Only ever called after the user confirmed in a dialog. */
export async function closeApps(keys: string[], mode: CloseMode): Promise<CloseOutcome[]> {
  if (!inTauri) {
    await new Promise((r) => setTimeout(r, 800));
    return keys.map((key) => ({ key, name: key, ok: true, message: null, canForce: false }));
  }
  return call<CloseOutcome[]>("close_apps", { keys, mode });
}

/** Reopens apps that were closed until the game ends. */
export async function reopenClosedApps(): Promise<CloseOutcome[]> {
  if (!inTauri) return [];
  return call<CloseOutcome[]>("reopen_closed_apps");
}

export async function relaunchAsAdmin(): Promise<void> {
  if (!inTauri) return;
  await call("relaunch_as_admin");
}

// ---------- Sessions and profiles ----------
// Outside Tauri these use the in-memory mock history, so the UI can be worked on in a browser.

export async function listSessions(gameExe: string | null = null): Promise<SessionReport[]> {
  if (!inTauri) return (await import("./mock")).mockSessions.filter((s) => !gameExe || s.gameExe === gameExe);
  return call<SessionReport[]>("list_sessions", { gameExe, limit: 200 }, QUIET);
}

export async function sessionReport(id: number): Promise<SessionReportView | null> {
  if (!inTauri) return (await import("./mock")).mockReportView(id);
  return call<SessionReportView | null>("session_report", { id }, QUIET);
}

/** How a session went over time; `null` for one saved before timelines were. */
export async function sessionTimeline(id: number): Promise<Timeline | null> {
  if (!inTauri) return (await import("./mock")).mockTimeline(id);
  return call<Timeline | null>("session_timeline", { id }, QUIET);
}

/** What keeps coming back in a game, and how its frame rate went over its latest sessions. */
export async function gameInsights(gameExe: string): Promise<GameInsights> {
  if (!inTauri) return (await import("./mock")).mockInsights(gameExe);
  return call<GameInsights>("game_insights", { gameExe }, QUIET);
}

export async function deleteSession(id: number): Promise<void> {
  if (!inTauri) {
    const m = await import("./mock");
    m.mockSessions.splice(m.mockSessions.findIndex((s) => s.id === id), 1);
    return;
  }
  await call("delete_session", { id });
}

export async function getProfiles(): Promise<Profile[]> {
  if (!inTauri) return (await import("./mock")).mockProfiles;
  return call<Profile[]>("get_profiles", undefined, QUIET);
}

export async function saveProfile(profile: Profile): Promise<Profile> {
  if (!inTauri) {
    const m = await import("./mock");
    const i = m.mockProfiles.findIndex((p) => p.gameExe === profile.gameExe);
    if (i >= 0) m.mockProfiles[i] = profile;
    else m.mockProfiles.push(profile);
    return profile;
  }
  return call<Profile>("save_profile", { profile }, QUIET);
}

export async function listPowerPlans(): Promise<PowerPlan[]> {
  if (!inTauri) {
    return [
      { guid: "381b4222-f694-41f0-9685-ff5bb260df2e", name: "Balanced", active: true },
      { guid: "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c", name: "High performance", active: false },
    ];
  }
  return call<PowerPlan[]>("list_power_plans", undefined, QUIET);
}

// ---------- PC check ----------

export async function runSetupCheck(): Promise<SetupReport> {
  if (!inTauri) return (await import("./mock")).mockSetupReport();
  return call<SetupReport>("run_setup_check", undefined, QUIET);
}

/** Opens one of a fixed set of Windows Settings pages. */
export async function openSettingsPage(page: SettingsPage): Promise<void> {
  if (!inTauri) return;
  await call("open_settings_page", { page });
}

export async function runningApps(): Promise<string[]> {
  if (!inTauri) return ["chrome.exe", "OneDrive.exe", "Spotify.exe", "Discord.exe", "steamwebhelper.exe"];
  return call<string[]>("running_apps", undefined, QUIET);
}

// ---------- Updates, diagnostics and links ----------

/** Looks for a new version now. The result arrives in the next snapshot's `update`. */
export async function checkForUpdates(): Promise<void> {
  if (!inTauri) return;
  await call("check_for_updates", undefined, QUIET);
}

/** Closes FrameCulprit and runs the downloaded installer, which starts the new version. Refused while a game runs. */
export async function installUpdate(): Promise<void> {
  if (!inTauri) return;
  await call("install_update", undefined, QUIET);
}

/** Versions, hardware, permissions and the last crash, for a bug report. */
export async function getDiagnostics(): Promise<string> {
  if (!inTauri) return "FrameCulprit 1.0.0 (browser preview)\nWindows: unknown\nLast crash: none\n";
  return call<string>("diagnostics", undefined, QUIET);
}

/** Opens one of FrameCulprit's own pages in the browser. */
export async function openLink(link: Link): Promise<void> {
  if (!inTauri) return;
  await call("open_link", { link });
}

/** The pages that exist. A link without an address isn't in the list, so its button stays hidden. */
export async function availableLinks(): Promise<Link[]> {
  if (!inTauri) return ["website", "issues", "releases"];
  return call<Link[]>("available_links", undefined, QUIET);
}

export async function openLogsFolder(): Promise<void> {
  if (!inTauri) return;
  await call("open_logs_folder");
}

// ---------- A/B compare, files ----------

/** Report `a` with `b` alongside as its comparison. */
export async function compareReports(a: number, b: number): Promise<SessionReportView | null> {
  if (!inTauri) return (await import("./mock")).mockReportView(a, b);
  return call<SessionReportView | null>("compare_reports", { a, b }, QUIET);
}

/** Shows one of a report's CSV files in Explorer. */
export async function revealReportFile(id: number, index: number): Promise<void> {
  if (!inTauri) return;
  await call("reveal_report_file", { id, index });
}

/** Saves a share image to Pictures/FrameCulprit and shows it in Explorer; returns the path. */
export async function saveShareCard(png: Uint8Array, name: string): Promise<string> {
  if (!inTauri) {
    const url = URL.createObjectURL(new Blob([png as BlobPart], { type: "image/png" }));
    window.open(url, "_blank");
    return "(browser preview)";
  }
  return call<string>("save_share_card", { png: Array.from(png), name }, QUIET);
}

// ---------- FPS limiter (driver cap) ----------

/** Whether the graphics driver can cap this game (NVIDIA), and the cap it applies now. */
export async function driverCapStatus(exe: string): Promise<DriverCapStatus> {
  if (!inTauri) return { supported: true, current: exe === "cs2.exe" ? 237 : null, message: null };
  return call<DriverCapStatus>("driver_cap_status", { exe }, QUIET);
}

/** Writes the game's cap into the NVIDIA driver (`null` removes it). May show one UAC prompt. */
export async function setDriverCap(exe: string, fps: number | null): Promise<string> {
  if (!inTauri) return fps ? `The NVIDIA driver now caps ${exe} at ${fps} FPS.` : `Removed the driver cap for ${exe}.`;
  return call<string>("set_driver_cap", { exe, fps }, QUIET);
}

// ---------- DLSS comparison ----------
// Progress and results arrive in the snapshot's `dlss`.

/** Measures the running game in one mode: a 5 s countdown, then 30 s of its frames. */
export async function dlssMeasure(mode: DlssMode): Promise<void> {
  if (!inTauri) return (await import("./mock")).mockDlss.measure(mode);
  await call("dlss_measure", { mode });
}

export async function dlssCancel(): Promise<void> {
  if (!inTauri) return (await import("./mock")).mockDlss.cancel();
  await call("dlss_cancel");
}

/** Forgets the results of the game on show. */
export async function dlssClear(): Promise<void> {
  if (!inTauri) return (await import("./mock")).mockDlss.clear();
  await call("dlss_clear");
}

// ---------- Clips ----------

/** Saves the last seconds of the game (instant replay); returns the file. */
export async function saveReplay(): Promise<string> {
  if (!inTauri) return String.raw`C:\Users\you\Videos\FrameCulprit\Counter-Strike 2 replay.mp4`;
  return call<string>("save_replay");
}

/** Starts recording the game, or stops the recording in progress. */
export async function toggleRecording(): Promise<void> {
  if (!inTauri) return;
  await call("toggle_recording");
}

export async function dismissClip(): Promise<void> {
  if (!inTauri) return;
  await call("dismiss_clip");
}

/** Asks where clips should be saved, with Windows' folder dialog. `null` when the user cancelled. */
export async function pickClipsFolder(): Promise<string | null> {
  if (!inTauri) return String.raw`D:\Clips`;
  return call<string | null>("pick_clips_folder");
}

/** Shows the newest clip in Explorer, or opens the clips folder. */
export async function revealClips(): Promise<void> {
  if (!inTauri) return;
  await call("reveal_clips");
}

/** FrameCulprit's recordings and replay clips in the clips folder, newest first. */
export async function listRecordings(): Promise<RecordingFile[]> {
  if (!inTauri) return (await import("./mock")).mockRecordings();
  return call<RecordingFile[]>("list_recordings", undefined, QUIET);
}

/** Plays a recording in the user's own video player. Takes the file name from the list, never a path. */
export async function openRecording(name: string): Promise<void> {
  if (!inTauri) return;
  await call("open_recording", { name }, QUIET);
}

/** Shows a recording in Explorer. */
export async function revealRecording(name: string): Promise<void> {
  if (!inTauri) return;
  await call("reveal_recording", { name }, QUIET);
}

/** Moves a recording to the Recycle Bin. */
export async function deleteRecording(name: string): Promise<void> {
  if (!inTauri) return (await import("./mock")).mockDeleteRecording(name);
  await call("delete_recording", { name }, QUIET);
}

// ---------- Tuning ----------
// Everything is undone after 15 s unless kept, and goes back to stock when FrameCulprit closes.

/** Tries new settings: the graphics card's, and the fans with `set`. */
export async function tuningApply(gpu: GpuTune, fansOn: boolean, set: FanSet): Promise<void> {
  if (!inTauri) return (await import("./mock")).mockTuning.apply(gpu, fansOn, set);
  await call("tuning_apply", { gpu, fansOn, set }, QUIET);
}

/** Keeps what's being tried and saves it. */
export async function tuningKeep(): Promise<Settings | null> {
  if (!inTauri) {
    (await import("./mock")).mockTuning.keep();
    return null;
  }
  return call<Settings>("tuning_keep", undefined, QUIET);
}

export async function tuningRevert(): Promise<void> {
  if (!inTauri) return (await import("./mock")).mockTuning.revert();
  await call("tuning_revert");
}

/** Everything back to stock now (fan sets are kept). */
export async function tuningReset(): Promise<Settings | null> {
  if (!inTauri) {
    (await import("./mock")).mockTuning.reset();
    return null;
  }
  return call<Settings>("tuning_reset", undefined, QUIET);
}

export async function tuningOptions(enabled: boolean, applyAtStart: boolean): Promise<Settings | null> {
  if (!inTauri) {
    (await import("./mock")).mockTuning.options(enabled, applyAtStart);
    return null;
  }
  return call<Settings>("tuning_options", { enabled, applyAtStart }, QUIET);
}

export async function tuningDeleteSet(name: string): Promise<Settings | null> {
  if (!inTauri) {
    (await import("./mock")).mockTuning.deleteSet(name);
    return null;
  }
  return call<Settings>("tuning_delete_set", { name }, QUIET);
}

export async function tuningDismissNotice(): Promise<void> {
  if (!inTauri) return;
  await call("tuning_dismiss_notice");
}
