import type { ClipStatus } from "../bindings/ClipStatus";
import { dismissClip, revealClips, saveReplay, toggleRecording } from "../lib/backend";
import { reported } from "../lib/errors";
import { fileName, recordingRate, sessionClock } from "../lib/format";
import { CloseIcon } from "../ui/icons";

/** How long "Clip saved" stays on the dashboard. */
const SAVED_SHOW_MS = 15_000;

/**
 * Under the top bar: a recording in progress, the clip that was just saved, instant replay ready, or, whenever a
 * game runs, the way to start recording it. A hotkey Windows refused (another app has it) is never offered: the
 * strip says so instead, and the buttons still work.
 */
export function ClipStrip({ clips, nowMs, gameRunning }: { clips: ClipStatus; nowMs: number; gameRunning: boolean }) {
  const dismiss = () => dismissClip().catch(reported);
  const record = (
    <button type="button" className="btn small" onClick={() => toggleRecording().catch(reported)}>
      Record
    </button>
  );

  if (clips.message) {
    return (
      <div className="session-strip" role="status">
        <span className="c-warn">{clips.message}</span>
        <span className="strip-actions">
          <button type="button" className="icon-btn small" aria-label="Dismiss" onClick={dismiss}>
            <CloseIcon />
          </button>
        </span>
      </div>
    );
  }

  if (clips.recording) {
    return (
      <div className="session-strip rec-strip" aria-live="polite">
        <span>
          <span className="rec-dot" aria-hidden="true" /> <b>Recording</b> · <span className="mono">{sessionClock(clips.recordingS * 1000)}</span>
          {clips.captureFps != null && (
            <>
              {" "}
              · <span className="mono">{recordingRate(clips.captureFps, clips.fps)}</span>
            </>
          )}
          {!clips.hotkeyMessage && <> · press {clips.recordHotkey} to stop</>}
        </span>
        <span className="strip-actions">
          <button type="button" className="btn small" onClick={() => toggleRecording().catch(reported)}>
            Stop
          </button>
        </span>
      </div>
    );
  }

  if (clips.lastSaved && clips.lastSavedMs != null && nowMs - clips.lastSavedMs < SAVED_SHOW_MS) {
    return (
      <div className="session-strip" aria-live="polite">
        <span>
          <b>Clip saved:</b> <span className="clip-path">{fileName(clips.lastSaved)}</span>
        </span>
        <span className="strip-actions">
          <button type="button" className="btn small primary" onClick={() => revealClips().catch(reported)}>
            Show in folder
          </button>
          <button type="button" className="icon-btn small" aria-label="Dismiss" onClick={dismiss}>
            <CloseIcon />
          </button>
        </span>
      </div>
    );
  }

  if (clips.replayActive) {
    return (
      <div className="session-strip">
        <span className="muted">
          Instant replay: the last <span className="mono">{Math.round(clips.replayReadyS)}</span> s are ready
          {clips.hotkeyMessage ? (
            <>. {clips.hotkeyMessage}</>
          ) : (
            <>
              {" "}
              · press <b>{clips.saveHotkey}</b> to save · <b>{clips.recordHotkey}</b> records
            </>
          )}
        </span>
        <span className="strip-actions">
          <button type="button" className="btn small" onClick={() => saveReplay().catch(reported)}>
            Save now
          </button>
          {record}
        </span>
      </div>
    );
  }

  if (gameRunning) {
    return (
      <div className="session-strip">
        <span className="muted">
          Record this game at up to <span className="mono">{clips.fps}</span> FPS
          {clips.hotkeyMessage ? (
            <>. {clips.hotkeyMessage}</>
          ) : (
            <>
              : press <b>{clips.recordHotkey}</b> in the game to start and stop.
            </>
          )}
        </span>
        <span className="strip-actions">{record}</span>
      </div>
    );
  }
  return null;
}
