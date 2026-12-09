import type { SessionStatus } from "../bindings/SessionStatus";
import { fps } from "../lib/format";
import { duration } from "../lib/sessions";
import { useStore } from "../lib/store";
import { CloseIcon } from "../ui/icons";

/** Above the page: what the game's profile did, and the report of the session that just ended. */
export function SessionStrip({ session, gameRunning }: { session: SessionStatus | null; gameRunning: boolean }) {
  const dismissed = useStore((s) => s.dismissedReport);
  const dismiss = useStore((s) => s.dismissReport);
  const openReport = useStore((s) => s.setReportId);
  const r = session?.lastReport;
  const showReport = r != null && r.id > 0 && r.id !== dismissed && !gameRunning;
  const actions = gameRunning ? (session?.actions ?? []) : [];

  if (!showReport && actions.length === 0) return null;
  return (
    <div className="session-strip" aria-live="polite">
      {actions.length > 0 && (
        <span className="muted">
          Profile {session?.profile}: {actions.join(" · ")}
        </span>
      )}
      {showReport && r && (
        <>
          <span>
            <b>Session report:</b> {r.gameName} · {duration(r.durationS)}
            {r.frames > 0 && (
              <>
                {" "}
                · <span className="mono">{fps(r.avgFps)}</span> FPS avg · <span className="mono">{fps(r.low1Fps)}</span> 1% low · {r.stutters}{" "}
                stutter{r.stutters === 1 ? "" : "s"}
              </>
            )}
          </span>
          <span className="strip-actions">
            <button type="button" className="btn small primary" onClick={() => openReport(r.id)}>
              View report
            </button>
            <button type="button" className="icon-btn small" aria-label="Dismiss" onClick={() => dismiss(r.id)}>
              <CloseIcon />
            </button>
          </span>
        </>
      )}
    </div>
  );
}
