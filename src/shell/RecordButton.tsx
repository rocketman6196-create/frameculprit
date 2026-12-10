import type { ClipStatus } from "../bindings/ClipStatus";
import { toggleRecording } from "../lib/backend";
import { reported } from "../lib/errors";
import { sessionClock } from "../lib/format";
import { useStore } from "../lib/store";
import { hint } from "../ui/hint";
import { RecordIcon } from "../ui/icons";

/**
 * In every page's header, beside the game: start or stop a recording without hunting for it. With no game running
 * the button can't record (only a game's window is captured), so it says why and opens the Recording page instead.
 */
export function RecordButton({ clips, gameRunning }: { clips: ClipStatus | null; gameRunning: boolean }) {
  const go = useStore((s) => s.go);
  const toggle = () => toggleRecording().catch(reported);

  if (clips?.recording) {
    return (
      <button
        type="button"
        className="btn record-btn live"
        onClick={toggle}
        aria-label={`Stop recording, ${sessionClock(clips.recordingS * 1000)} so far`}
        {...hint(clips.hotkeyMessage ? "Stop recording" : `Stop recording (${clips.recordHotkey})`)}
      >
        <span className="rec-dot" aria-hidden="true" />
        <span className="mono">{sessionClock(clips.recordingS * 1000)}</span>
        <span>Stop</span>
      </button>
    );
  }

  if (!gameRunning) {
    return (
      <button
        type="button"
        className="btn record-btn idle"
        aria-label="Record: no game running. Opens the Recording page."
        onClick={() => go("recording")}
        {...hint("Start a game first: recording captures the game's window. Click to open the Recording page.")}
      >
        <RecordIcon />
        <span>Record</span>
      </button>
    );
  }

  return (
    <button
      type="button"
      className="btn record-btn"
      onClick={toggle}
      {...hint(clips && !clips.hotkeyMessage ? `Record this game (${clips.recordHotkey})` : "Record this game")}
    >
      <RecordIcon />
      <span>Record</span>
    </button>
  );
}
