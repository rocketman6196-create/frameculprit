import { useCallback, useEffect, useState } from "react";
import type { SessionReport } from "../bindings/SessionReport";
import { listSessions } from "../lib/backend";
import { errorText } from "../lib/errors";
import { fps } from "../lib/format";
import { comparePair, filterSessions, gamesIn, prunePicked, togglePick, type Kind } from "../lib/history";
import { duration, when } from "../lib/sessions";
import { useStore } from "../lib/store";
import { GamesView } from "../features/GameInsights";
import { RecordingsList } from "../features/RecordingsList";
import { Segmented, Select } from "../ui/controls";
import { EmptyState, ErrorState, Skeleton } from "../ui/states";
import { HistoryIcon } from "../ui/icons";

type View = "sessions" | "games" | "recordings";

/** Session reports, what they say about a game together, and the recordings and replay clips saved while playing. */
export function HistoryPage() {
  const [view, setView] = useState<View>("sessions");
  return (
    <>
      <div className="toolbar">
        <Segmented
          label="Show"
          value={view}
          onChange={setView}
          options={[
            { value: "sessions", label: "Sessions" },
            { value: "games", label: "Games" },
            { value: "recordings", label: "Recordings" },
          ]}
        />
      </div>
      {view === "sessions" ? <SessionsView /> : view === "games" ? <GamesView /> : <RecordingsList />}
    </>
  );
}

/** Every saved session, newest first, filterable by game; pick any two to compare. Benchmark runs saved before
 * 1.2.0 are listed too, with a filter that shows only when there are some. */
function SessionsView() {
  const openReport = useStore((s) => s.setReportId);
  const openCompare = useStore((s) => s.openCompare);
  const reportId = useStore((s) => s.reportId);
  // A run that just ended is in the snapshot before anyone asks for the list again.
  const latest = useStore((s) => s.snapshot?.session.lastReport?.id ?? null);
  const [sessions, setSessions] = useState<SessionReport[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [game, setGame] = useState("");
  const [kind, setKind] = useState<Kind>("all");
  const [picking, setPicking] = useState(false);
  const [picked, setPicked] = useState<number[]>([]);

  const load = useCallback(() => {
    let live = true;
    setLoading(true);
    listSessions()
      .then((s) => {
        if (!live) return;
        setSessions(s);
        setError(null);
        // A run deleted from its report can't stay picked.
        setPicked((p) => prunePicked(p, s));
      })
      .catch((e) => live && setError(errorText(e)))
      .finally(() => live && setLoading(false));
    return () => {
      live = false;
    };
  }, []);

  // Load when the page opens, after a report closes (it may have been deleted), and when a new run is saved.
  useEffect(() => {
    if (reportId != null) return;
    return load();
  }, [reportId, latest, load]);

  if (error && !sessions) return <ErrorState title="The history couldn't be read" error={error} onRetry={load} busy={loading} />;
  if (!sessions) return <Skeleton rows={6} tall label="Loading the history…" />;

  const games = gamesIn(sessions);
  const shown = filterSessions(sessions, game, kind);
  const hasBench = sessions.some((s) => s.kind === "benchmark");
  // The newer run is "this run"; the older one is what it's compared with.
  const pair = comparePair(picked, sessions);
  const stopPicking = () => {
    setPicking(false);
    setPicked([]);
  };

  if (sessions.length === 0) {
    return (
      <EmptyState title="No sessions yet" icon={<HistoryIcon />}>
        Play for at least a minute and FrameCulprit saves a report when the game closes. Each one is compared with the
        session before it, and you can pick any two to compare.
      </EmptyState>
    );
  }

  return (
    <>
      <div className="toolbar">
        {hasBench && (
          <Segmented
            label="Show"
            value={kind}
            onChange={setKind}
            options={[
              { value: "all", label: "All" },
              { value: "session", label: "Sessions" },
              { value: "benchmark", label: "Benchmarks" },
            ]}
          />
        )}
        {games.length > 1 && (
          <Select aria-label="Game" value={games.some((g) => g.exe === game) ? game : ""} onChange={(e) => setGame(e.target.value)}>
            <option value="">All games</option>
            {games.map(({ exe, name }) => (
              <option key={exe} value={exe}>
                {name}
              </option>
            ))}
          </Select>
        )}
        <span className="grow" />
        {sessions.length > 1 &&
          (picking ? (
            <div className="compare-bar" role="group" aria-label="Compare two runs">
              <span className="muted" role="status">
                {pair ? "Ready to compare." : `Pick ${2 - picked.length} more.`}
              </span>
              <button type="button" className="btn small primary" disabled={!pair} onClick={() => pair && openCompare(pair[0].id, pair[1].id)}>
                Compare
              </button>
              <button type="button" className="btn small" onClick={stopPicking}>
                Cancel
              </button>
            </div>
          ) : (
            <button type="button" className="btn small" onClick={() => setPicking(true)}>
              Compare two runs (A/B)
            </button>
          ))}
      </div>

      {error && (
        <p className="c-warn" role="alert">
          The list couldn't be refreshed, so it may be out of date. {error}
        </p>
      )}

      {shown.length === 0 ? (
        <EmptyState title="Nothing matches">No saved run matches what is chosen above.</EmptyState>
      ) : (
        <ul className="history">
          {shown.map((s) => (
            <li key={s.id}>
              <button
                type="button"
                aria-pressed={picking ? picked.includes(s.id) : undefined}
                className={picking && picked.includes(s.id) ? "picked" : ""}
                onClick={() => (picking ? setPicked((p) => togglePick(p, s.id)) : openReport(s.id))}
              >
                <span className="h-game">
                  <b>{s.gameName}</b>
                  {s.kind === "benchmark" && <span className="pill-tag">Benchmark</span>}
                </span>
                <span className="h-when">{when(s.startedMs)}</span>
                <span className="h-length">{s.kind === "benchmark" ? `${Math.round(s.durationS)} s` : duration(s.durationS)}</span>
                {s.frames > 0 ? (
                  <>
                    <span className="h-num">
                      <span className="mono">{fps(s.avgFps)}</span> avg
                    </span>
                    <span className="h-num">
                      <span className="mono">{fps(s.low1Fps)}</span> 1% low
                    </span>
                    <span className="h-num">
                      <span className="mono">{s.stutters}</span> stutter{s.stutters === 1 ? "" : "s"}
                    </span>
                  </>
                ) : (
                  <span className="h-none">No frame timing</span>
                )}
              </button>
            </li>
          ))}
        </ul>
      )}
    </>
  );
}
