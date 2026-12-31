import { useEffect, useState, type KeyboardEvent, type PointerEvent } from "react";
import type { Culprit } from "../bindings/Culprit";
import type { GameInsights as Insights } from "../bindings/GameInsights";
import type { Profile } from "../bindings/Profile";
import type { SessionReport } from "../bindings/SessionReport";
import type { TrendPoint } from "../bindings/TrendPoint";
import { gameInsights, getProfiles, listSessions } from "../lib/backend";
import { errorText } from "../lib/errors";
import { fps } from "../lib/format";
import { gamesIn } from "../lib/history";
import { chanceText, culpritCount, listOf, noCulprits, shiftDetail, shiftText } from "../lib/insights";
import { appInProfile, profileToEdit } from "../lib/profile";
import { when } from "../lib/sessions";
import { useStore } from "../lib/store";
import { axis, linePath } from "../lib/timeline";
import { Select } from "../ui/controls";
import { HistoryIcon } from "../ui/icons";
import { EmptyState, ErrorState, Section, Skeleton } from "../ui/states";

type Data = { insights: Insights; profiles: Profile[] };

/** One game over its latest sessions: what keeps causing stutters, and how its frame rate went. */
export function GamesView() {
  const reportId = useStore((s) => s.reportId);
  const profileFor = useStore((s) => s.profileFor);
  const latest = useStore((s) => s.snapshot?.session.lastReport?.id ?? null);
  const [sessions, setSessions] = useState<SessionReport[] | null>(null);
  /** Empty for the game played last. */
  const [chosen, setChosen] = useState("");
  const [data, setData] = useState<Data | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [attempt, setAttempt] = useState(0);

  // Again after a report closes (it may have been deleted) and when a new session is saved.
  useEffect(() => {
    if (reportId != null) return;
    let live = true;
    listSessions()
      .then((s) => live && setSessions(s.filter((r) => r.kind === "session")))
      .catch((e) => live && setError(errorText(e)));
    return () => {
      live = false;
    };
  }, [reportId, latest, attempt]);

  const games = sessions ? gamesIn(sessions) : [];
  const game = games.find((g) => g.exe === chosen) ?? games[0];
  const exe = game?.exe;

  useEffect(() => setData(null), [exe]);

  // Again after the profile editor closes: it may have changed what the profile does about an app.
  useEffect(() => {
    if (!exe || profileFor != null || reportId != null) return;
    let live = true;
    Promise.all([gameInsights(exe), getProfiles().catch(() => [] as Profile[])])
      .then(([insights, profiles]) => {
        if (!live) return;
        setData({ insights, profiles });
        setError(null);
      })
      .catch((e) => live && setError(errorText(e)));
    return () => {
      live = false;
    };
  }, [exe, profileFor, reportId, latest, attempt]);

  if (error) {
    return (
      <ErrorState
        title="The history couldn't be read"
        error={error}
        onRetry={() => {
          setError(null);
          setAttempt((n) => n + 1);
        }}
      />
    );
  }
  if (sessions && !game) {
    return (
      <EmptyState title="No games yet" icon={<HistoryIcon />}>
        After a few sessions of a game, this shows which apps keep causing its stutters, and whether its frame rate changed
        after a driver, Windows or game update.
      </EmptyState>
    );
  }
  if (!game) return <Skeleton rows={6} tall label="Loading the history…" />;

  return (
    <>
      {games.length > 1 && (
        <div className="toolbar">
          <Select aria-label="Game" value={game.exe} onChange={(e) => setChosen(e.target.value)}>
            {games.map(({ exe, name }) => (
              <option key={exe} value={exe}>
                {name}
              </option>
            ))}
          </Select>
        </div>
      )}
      {data ? (
        <>
          <Culprits i={data.insights} profile={profileToEdit(data.profiles, game.exe)} gameName={game.name} />
          <Trend i={data.insights} />
        </>
      ) : (
        <Skeleton rows={6} tall label="Loading this game's sessions…" />
      )}
    </>
  );
}

function Culprits({ i, profile, gameName }: { i: Insights; profile: Profile; gameName: string }) {
  const edit = useStore((s) => s.editProfile);
  const action = (c: Culprit) => {
    if (c.blocked === "windows") return <span className="muted">Part of Windows or a service, so a profile can't change it.</span>;
    if (c.blocked === "protected") return <span className="muted">Protected, so a profile leaves it alone.</span>;
    const now = appInProfile(profile, c.name);
    if (now === "close") return <span className="muted">Already closed while you play.</span>;
    return (
      <>
        {now === "lower" ? (
          <span className="muted">Its priority is already lowered.</span>
        ) : (
          <button type="button" className="btn small" onClick={() => edit({ gameExe: profile.gameExe, gameName, app: c.name, action: "lower" })}>
            Lower its priority
          </button>
        )}
        <button type="button" className="btn small" onClick={() => edit({ gameExe: profile.gameExe, gameName, app: c.name, action: "close" })}>
          Close it while I play
        </button>
      </>
    );
  };

  return (
    <Section title="Keeps turning up at stutters" about="Apps that were busy at the moment of a stutter clearly more often than the rest of the time. That makes them suspects; it isn't proof.">
      {i.culprits.length === 0 ? (
        <p>{noCulprits(i)}</p>
      ) : (
        <ul className="culprits">
          {i.culprits.map((c) => (
            <li key={c.name}>
              <div>
                <b>{c.name}</b>
                <p>
                  {culpritCount(c, i.checkedSessions)}. <span className="muted">{chanceText(c)}</span>
                </p>
              </div>
              <div className="culprit-actions">{action(c)}</div>
            </li>
          ))}
        </ul>
      )}
      {i.loading && (
        <p>
          The game's own loading: {culpritCount(i.loading, i.checkedSessions)}. That's the game reading from disk, not another app.
        </p>
      )}
      {i.usuallyBusy.length > 0 && (
        <p className="muted">
          Not suspects: {listOf(i.usuallyBusy)}. Busy at some stutters, but about as often when nothing stutters.
        </p>
      )}
    </Section>
  );
}

const W = 720;
const H = 200;
const PAD = { l: 38, r: 12, t: 10, b: 24 };

function Trend({ i }: { i: Insights }) {
  const openReport = useStore((s) => s.setReportId);
  const marked = i.trend.filter((p) => p.changes.length > 0).reverse();
  return (
    <Section title="Frame rate from session to session" about="Sessions saved by version 1.3.0 or later. Different places in a game run differently, so a single low session says little.">
      {i.trend.length < 2 ? (
        <p>{i.trend.length === 0 ? "No session with frame timing yet." : "One session so far. The graph starts with the second."}</p>
      ) : (
        <TrendChart points={i.trend} onOpen={openReport} />
      )}
      {i.shifts.length > 0 && (
        <ul className="shifts">
          {i.shifts.map((s) => (
            <li key={`${s.id} ${s.metric}`}>
              <b>{shiftText(s)}</b> <span className="muted">{shiftDetail(s)}</span>
            </li>
          ))}
        </ul>
      )}
      {marked.length > 0 && (
        <div className="changes">
          <h3 className="label">What changed</h3>
          <ul>
            {marked.map((p) => (
              <li key={p.id}>
                <span className="muted">{when(p.startedMs)}:</span> {p.changes.join(" · ")}
              </li>
            ))}
          </ul>
        </div>
      )}
    </Section>
  );
}

/** Average FPS and 1% low of each session, evenly spaced, with a line where something changed. */
function TrendChart({ points, onOpen }: { points: TrendPoint[]; onOpen: (id: number) => void }) {
  const [at, setAt] = useState<number | null>(null);
  const n = points.length;
  const avg = points.map((p) => p.fps);
  const low = points.map((p) => p.low1Fps);
  const { min, max, ticks } = axis([...avg, ...low], 0);
  const slot = (W - PAD.l - PAD.r) / n;
  const x = (i: number) => PAD.l + (i + 0.5) * slot;
  const y = (v: number) => PAD.t + (1 - (v - min) / (max - min)) * (H - PAD.t - PAD.b);

  const indexAt = (e: PointerEvent<SVGSVGElement>) => {
    const box = e.currentTarget.getBoundingClientRect();
    if (box.width === 0) return null;
    return Math.max(0, Math.min(n - 1, Math.floor((((e.clientX - box.left) / box.width) * W - PAD.l) / slot)));
  };
  const onKey = (e: KeyboardEvent) => {
    if (e.key === "Enter" && at != null) {
      e.preventDefault();
      onOpen(points[at]!.id);
      return;
    }
    // From nowhere, the first key press goes to the latest session.
    const to: Record<string, number> = { ArrowRight: at == null ? n - 1 : at + 1, ArrowLeft: at == null ? n - 1 : at - 1, Home: 0, End: n - 1 };
    const next = to[e.key];
    if (next === undefined) return;
    e.preventDefault();
    setAt(Math.max(0, Math.min(n - 1, next)));
  };

  const p = at == null ? null : points[at];
  const spoken = p ? [when(p.startedMs), `${fps(p.fps)} FPS`, p.low1Fps != null && `1% low ${fps(p.low1Fps)}`, ...p.changes].filter(Boolean).join(", ") : "No session chosen";

  return (
    <figure className="timeline trend">
      <div className="timeline-now">
        {p ? (
          <>
            <span>{when(p.startedMs)}</span>
            <span>
              <span className="mono">{fps(p.fps)}</span> <span className="muted">average FPS</span>
            </span>
            {p.low1Fps != null && (
              <span>
                <span className="mono">{fps(p.low1Fps)}</span> <span className="muted">1% low</span>
              </span>
            )}
            {p.changes.map((c) => (
              <span key={c}>{c}</span>
            ))}
          </>
        ) : (
          <span className="muted">Point at a session to see its numbers; click to open its report.</span>
        )}
      </div>
      <div
        className="timeline-plot"
        role="slider"
        tabIndex={0}
        aria-label="Session"
        aria-valuemin={1}
        aria-valuemax={n}
        aria-valuenow={(at ?? n - 1) + 1}
        aria-valuetext={spoken}
        onKeyDown={onKey}
        onBlur={() => setAt(null)}
      >
        <svg
          viewBox={`0 0 ${W} ${H}`}
          aria-hidden="true"
          onPointerMove={(e) => setAt(indexAt(e))}
          onPointerLeave={() => setAt(null)}
          onClick={() => p && onOpen(p.id)}
        >
          <rect width={W} height={H} fill="transparent" />
          {ticks.map((v) => (
            <g key={v}>
              <line x1={PAD.l} x2={W - PAD.r} y1={y(v)} y2={y(v)} className="grid" />
              <text x={PAD.l - 6} y={y(v) + 4} textAnchor="end">
                {v}
              </text>
            </g>
          ))}
          {points.map((q, i) => q.changes.length > 0 && <line key={q.id} x1={x(i) - slot / 2} x2={x(i) - slot / 2} y1={PAD.t} y2={H - PAD.b} className="change" />)}
          <path d={linePath(low, x, y)} className="line b" />
          <path d={linePath(avg, x, y)} className="line a" />
          {points.map((q, i) => (
            <g key={q.id}>
              {q.low1Fps != null && <circle cx={x(i)} cy={y(q.low1Fps)} r={i === at ? 5 : 3.5} className="dot b" />}
              <circle cx={x(i)} cy={y(q.fps)} r={i === at ? 5 : 3.5} className="dot a" />
            </g>
          ))}
          {[0, n - 1].map((i) => (
            <text key={i} x={x(i)} y={H - 6} textAnchor={i === 0 ? "start" : "end"}>
              {new Date(points[i]!.startedMs).toLocaleDateString(undefined, { day: "numeric", month: "short" })}
            </text>
          ))}
        </svg>
      </div>
      <figcaption>
        <span className="key a" /> Average FPS <span className="key b" /> 1% low
        {points.some((q) => q.changes.length > 0) && (
          <>
            {" "}
            <span className="key change" /> Something changed
          </>
        )}
      </figcaption>
    </figure>
  );
}
