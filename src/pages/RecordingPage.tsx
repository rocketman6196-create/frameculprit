import { ClipSettings } from "../features/ClipSettings";
import { revealClips, saveReplay, toggleRecording } from "../lib/backend";
import { reported } from "../lib/errors";
import { fileName, recordingRate, sessionClock } from "../lib/format";
import { updateSettings as update } from "../lib/settings";
import { useSettings, useStore } from "../lib/store";
import { Section } from "../ui/states";

/**
 * Everything about recording in one place: start and stop, save the replay, find the last clip, and the settings
 * that shape the files. The header's Record button and the hotkeys do the same from anywhere.
 */
export function RecordingPage() {
  const settings = useSettings();
  const clips = useStore((s) => s.snapshot?.clips ?? null);
  const game = useStore((s) => s.snapshot?.game ?? null);
  const recording = clips?.recording ?? false;

  return (
    <div className="recording-page">
      <Section
        title={recording ? "Recording now" : game ? `Ready to record ${game.name}` : "No game running"}
        about={
          recording
            ? "The game's window is going into a video file. Stop it here, with the button at the top, or with the hotkey."
            : game
              ? "Only the game's window is recorded, never other apps or the FrameCulprit overlay."
              : "Start a game to record it: FrameCulprit captures the game's window, so there is nothing to record until one runs."
        }
        className={recording ? "rec-controls live" : "rec-controls"}
      >
        {recording && clips && (
          <p className="rec-now" aria-live="polite">
            <span className="rec-dot" aria-hidden="true" /> <span className="mono">{sessionClock(clips.recordingS * 1000)}</span>
            {clips.captureFps != null && (
              <>
                {" "}
                · <span className="mono">{recordingRate(clips.captureFps, clips.fps)}</span>
              </>
            )}
          </p>
        )}

        <div className="button-row">
          <button
            type="button"
            className={`btn ${recording ? "danger" : "primary"}`}
            disabled={!recording && !game}
            onClick={() => toggleRecording().catch(reported)}
          >
            {recording ? "Stop recording" : "Start recording"}
          </button>
          <button type="button" className="btn" disabled={!clips?.replayActive} onClick={() => saveReplay().catch(reported)}>
            {clips?.replayActive ? `Save the last ${Math.round(clips.replayReadyS)} s` : "Save replay"}
          </button>
          <button type="button" className="btn" onClick={() => revealClips().catch(reported)}>
            Open clips folder
          </button>
        </div>

        <dl className="status-list">
          <dt>Hotkeys</dt>
          <dd>
            {clips?.hotkeyMessage ? (
              <span className="c-warn">{clips.hotkeyMessage}</span>
            ) : (
              <>
                <b>{settings.clips.recordHotkey}</b> starts and stops a recording · <b>{settings.clips.saveHotkey}</b> saves the replay
              </>
            )}
          </dd>
          <dt>Instant replay</dt>
          <dd>
            {clips?.replayActive
              ? `On: the last ${Math.round(clips.replayReadyS)} s are ready to save.`
              : settings.clips.replay
                ? "On: it starts when a game runs."
                : "Off. Turn it on below to keep the last moments ready to save."}
          </dd>
          <dt>Last clip</dt>
          <dd>
            {clips?.lastSaved ? (
              <>
                <span className="clip-path">{fileName(clips.lastSaved)}</span>{" "}
                <button type="button" className="fix-link" onClick={() => revealClips().catch(reported)}>
                  Show in folder →
                </button>
              </>
            ) : (
              "None yet in this session."
            )}
          </dd>
        </dl>
      </Section>

      <ClipSettings clips={settings.clips} hotkeyMessage={clips?.hotkeyMessage ?? null} screenHz={clips?.screenHz ?? null} onChange={(c) => update({ clips: c })} />
    </div>
  );
}
