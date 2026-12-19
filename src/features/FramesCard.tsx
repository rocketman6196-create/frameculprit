import type { EnvInfo } from "../bindings/EnvInfo";
import type { FramesView } from "../bindings/FramesView";
import type { PresentMode } from "../bindings/PresentMode";
import { allowFrameCapture, relaunchAsAdmin } from "../lib/backend";
import { frameSplit } from "../lib/dlss";
import { EXPLAIN } from "../lib/explain";
import { DASH, fps } from "../lib/format";
import { settingsFromBackend } from "../lib/settings";
import { AnimatedNumber } from "../ui/AnimatedNumber";
import { hint } from "../ui/hint";
import { Card, CardHead, Tile } from "../ui/primitives";
import { reported } from "../lib/errors";

const MODE_LABEL: Record<PresentMode, string> = {
  exclusiveFullscreen: "Exclusive fullscreen",
  independentFlip: "Direct flip (lowest latency)",
  composed: "Windowed · composed",
  unknown: "Present mode unknown",
};

const STATE_PILL: Record<FramesView["state"], { cls: string; label: string }> = {
  noGame: { cls: "idle", label: "Waiting" },
  starting: { cls: "idle", label: "Starting" },
  capturing: { cls: "normal", label: "Live" },
  paused: { cls: "idle", label: "Paused" },
  needsPermission: { cls: "warm", label: "Needs permission" },
  unavailable: { cls: "warm", label: "Unavailable" },
};

export function FramesCard({
  frames,
  env,
  overlayBlocked = false,
  widgetInstalled = false,
  capReminder = null,
}: {
  frames: FramesView | null;
  env: EnvInfo | null;
  overlayBlocked?: boolean;
  widgetInstalled?: boolean;
  capReminder?: string | null;
}) {
  const state = frames?.state ?? "noGame";
  const live = state === "capturing" || state === "paused";
  const split = live ? frameSplit(frames) : null;
  const pill = STATE_PILL[state];
  const sub = live && frames?.presentMode ? MODE_LABEL[frames.presentMode] : subFor(state);

  return (
    <Card className="frames">
      <CardHead
        label="Frames"
        sub={<span {...(live ? hint(EXPLAIN.presentMode) : {})}>{sub}</span>}
        right={<span className={`pill ${pill.cls}`}>{pill.label}</span>}
      />

      <div className="headline">
        <div {...hint(EXPLAIN.fps)}>
          <AnimatedNumber value={live ? frames?.avgFps : null} className="big" />
          <span className="unit">{split ? "FPS on screen" : "FPS avg"}</span>
        </div>
        <div className="peak">
          <div {...hint(EXPLAIN.fpsCap)}>
            Cap <span className="mono">{live ? (frames?.capFps != null ? fps(frames.capFps) : "None") : DASH}</span>
          </div>
        </div>
      </div>

      {split && (
        <div className="note split" {...hint(EXPLAIN.frameGen)}>
          <span className="mono">{split.rendered}</span> rendered + <span className="mono">{split.generated}</span> generated
          {split.hidden > 0 && (
            <span {...hint(EXPLAIN.hiddenFrames)}>
              {" · "}
              <span className="mono">{split.hidden}</span> more never reached the screen
            </span>
          )}
        </div>
      )}

      <div className="note">
        {overlayBlocked ? (
          <span className="c-warn" {...hint(EXPLAIN.overlayExclusive)}>
            {widgetInstalled
              ? "Exclusive fullscreen: press Win+G and open the FrameCulprit widget, or switch the game to borderless."
              : "Exclusive fullscreen: the overlay can't show over the game. Switch the game to borderless to see it."}
          </span>
        ) : capReminder ? (
          <span className="c-warn">{capReminder}</span>
        ) : (
          <FramesNote frames={frames} env={env} />
        )}
      </div>

      <div className="tiles">
        <Tile
          label="1% low"
          value={live ? fps(frames?.low1Fps) : DASH}
          unit="fps"
          caption="Typical dips"
          explain={EXPLAIN.low1}
        />
        <Tile
          label="0.1% low"
          value={live ? fps(frames?.low01Fps) : DASH}
          unit="fps"
          caption={live && frames?.low01Warn ? "Far below avg" : "Worst hitches"}
          tone={live && frames?.low01Warn ? "warn" : null}
          explain={EXPLAIN.low01}
        />
        <Tile
          label="Frame time"
          value={live && frames?.frameTimeMs != null ? frames.frameTimeMs.toFixed(1) : DASH}
          unit="ms"
          caption="Lower is better"
          explain={EXPLAIN.frameTime}
        />
      </div>
    </Card>
  );
}

function subFor(state: FramesView["state"]): string {
  switch (state) {
    case "noGame":
      return "No game detected";
    case "starting":
      return "Starting frame capture…";
    case "needsPermission":
      return "Frame timing is off";
    case "unavailable":
      return "Frame capture unavailable";
    default:
      return "";
  }
}

function FramesNote({ frames, env }: { frames: FramesView | null; env: EnvInfo | null }) {
  const state = frames?.state ?? "noGame";

  if (state === "noGame") return <span>Start a game; FrameCulprit detects it automatically.</span>;
  if (state === "starting") return <span>Waiting for the game's first frames…</span>;
  if (state === "paused") return <span>The game isn't drawing frames right now (minimised or loading).</span>;
  if (state === "unavailable") return <span>{frames?.message ?? "PresentMon isn't running."}</span>;

  if (state === "needsPermission") {
    if (env?.perfLogUsersPending) {
      return <span>Permission added. Sign out of Windows and back in to turn on frame timing.</span>;
    }
    return (
      <span className="link-row">
        <button type="button" className="fix-link" onClick={() => relaunchAsAdmin().catch(reported)}>
          Run as admin →
        </button>
        <button
          type="button"
          className="fix-link"
          {...hint("Adds you to Windows' Performance Log Users group (one admin prompt). After you sign in again, frame timing works without admin.")}
          onClick={() =>
            allowFrameCapture()
              .then(settingsFromBackend)
              .catch(reported)
          }
        >
          Allow without admin (one-time) →
        </button>
      </span>
    );
  }

  // Capturing.
  const parts: React.ReactNode[] = [];
  if (frames && frames.stutters > 0) {
    parts.push(
      <span key="s" className="c-warn" {...hint(EXPLAIN.stutters)}>
        {frames.stutters} stutter{frames.stutters === 1 ? "" : "s"} in the last 60 s
      </span>,
    );
  } else {
    parts.push(
      <span key="s" {...hint(EXPLAIN.stutters)}>
        No stutters in the last 60 s
      </span>,
    );
  }
  if (frames?.gpuBusyPct != null) {
    parts.push(
      <span key="g" {...hint(EXPLAIN.gpuBusy)}>
        {" · "}GPU busy {Math.round(frames.gpuBusyPct)}% of each frame
      </span>,
    );
  }
  return <>{parts}</>;
}
