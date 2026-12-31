import { useEffect, useMemo, useState, type KeyboardEvent, type PointerEvent } from "react";
import type { TempUnit } from "../bindings/TempUnit";
import type { Timeline } from "../bindings/Timeline";
import { sessionTimeline } from "../lib/backend";
import { errorText } from "../lib/errors";
import { toUnit, unitSymbol } from "../lib/format";
import { axis, clock, dipPath, hasData, linePath, readings, stutterText, stuttersNear, timeTicks } from "../lib/timeline";

const W = 632;
const PAD = { l: 38, r: 8 };
/** Room for a graph's name above it. */
const TITLE = 20;
const LANE = 14;
const GAP = 10;

type Graph = {
  title: string;
  height: number;
  /** The line that gets the accent colour (FPS, or the graphics card), and the processor's, which is dashed. */
  main: (number | null)[];
  second?: (number | null)[];
  from?: number;
  isFps?: boolean;
};

/** How the session went from start to end: frame rate, temperatures and load over the same time, with every stutter. */
export function SessionTimeline({ id, stutters, unit }: { id: number; stutters: number; unit: TempUnit }) {
  const [timeline, setTimeline] = useState<Timeline | null | "loading">("loading");
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    setTimeline("loading");
    setError(null);
    sessionTimeline(id)
      .then((t) => live && setTimeline(t))
      .catch((e) => live && setError(errorText(e)));
    return () => {
      live = false;
    };
  }, [id]);

  if (error) {
    return (
      <p className="c-warn" role="alert">
        The session's timeline couldn't be read. {error}
      </p>
    );
  }
  if (timeline === "loading") return <p className="muted">Loading the timeline…</p>;
  if (!timeline || timeline.fps.length === 0) return <p className="muted">There's no timeline for this session: they're saved since version 1.4.0.</p>;
  return <TimelineGraphs t={timeline} stutters={stutters} unit={unit} />;
}

export function TimelineGraphs({ t, stutters, unit }: { t: Timeline; stutters: number; unit: TempUnit }) {
  /** The step pointed at, by mouse or keyboard. */
  const [at, setAt] = useState<number | null>(null);
  const n = t.fps.length;
  const totalS = n * t.stepS;

  // Drawn once: moving the pointer only moves the line and changes the text.
  const drawing = useMemo(() => {
    const x = (i: number) => PAD.l + ((i + 0.5) / n) * (W - PAD.l - PAD.r);
    const xOfTime = (s: number) => PAD.l + Math.min(1, s / totalS) * (W - PAD.l - PAD.r);
    const deg = (v: number | null) => (v == null ? null : toUnit(v, unit));
    const graphs: Graph[] = [
      { title: "FPS", height: 110, main: t.fps, from: 0, isFps: true },
      { title: `Temperature, ${unitSymbol(unit)}`, height: 60, main: t.gpuC.map(deg), second: t.cpuC.map(deg) },
      { title: "Load, %", height: 60, main: t.gpuPct, second: t.cpuPct, from: 0 },
    ].filter((g) => hasData(g.main) || (g.second != null && hasData(g.second)));

    let top = 0;
    const parts = graphs.map((g) => {
      const plotTop = top + TITLE;
      const { min, max, ticks } = axis([...g.main, ...(g.second ?? [])], g.from);
      const y = (v: number) => plotTop + (1 - (Math.min(v, max) - min) / (max - min)) * g.height;
      const lane = plotTop + g.height + 4;
      top = plotTop + g.height + GAP + (g.isFps ? LANE : 0);
      return (
        <g key={g.title}>
          <text x={PAD.l} y={plotTop - 8} className="name">
            {g.title}
          </text>
          {ticks.map((v) => (
            <g key={v}>
              <line x1={PAD.l} x2={W - PAD.r} y1={y(v)} y2={y(v)} className="grid" />
              <text x={PAD.l - 6} y={y(v) + 4} textAnchor="end">
                {v}
              </text>
            </g>
          ))}
          {g.isFps && <path d={dipPath(t, x, y)} className="dips" />}
          {g.second && <path d={linePath(g.second, x, y)} className="line b" />}
          <path d={linePath(g.main, x, y)} className="line a" />
          {g.isFps && <path d={t.stutters.map((s) => `M${xOfTime(s.atS).toFixed(1)},${lane}v${LANE - 4}`).join("")} className="stutters" />}
        </g>
      );
    });
    return { x, parts, xOfTime, bottom: top - GAP, twoLines: graphs.some((g) => g.second && hasData(g.second)), hasFps: graphs.some((g) => g.isFps) };
  }, [t, n, totalS, unit]);

  const height = drawing.bottom + 24;
  const move = (i: number) => setAt(Math.max(0, Math.min(n - 1, i)));
  const onPointer = (e: PointerEvent<SVGSVGElement>) => {
    const box = e.currentTarget.getBoundingClientRect();
    if (box.width === 0) return;
    const px = ((e.clientX - box.left) / box.width) * W;
    move(Math.floor(((px - PAD.l) / (W - PAD.l - PAD.r)) * n));
  };
  const onKey = (e: KeyboardEvent) => {
    const page = Math.max(1, Math.round(n / 10));
    const now = at ?? 0;
    const to: Record<string, number> = {
      ArrowRight: at == null ? 0 : now + 1,
      ArrowLeft: at == null ? n - 1 : now - 1,
      PageUp: now + page,
      PageDown: now - page,
      Home: 0,
      End: n - 1,
    };
    const next = to[e.key];
    if (next === undefined) return;
    e.preventDefault();
    move(next);
  };

  const values = at == null ? [] : readings(t, at, unit);
  // A stutter is a hair wide on screen, so one within a few pixels of the line counts as pointed at.
  const near = at == null ? [] : stuttersNear(t.stutters, (at + 0.5) * t.stepS, Math.max(t.stepS, totalS * 0.006));
  const stutterLine = near[0] ? stutterText(near[0]) + (near.length > 1 ? `, and ${near.length - 1} more here` : "") : null;
  const spoken = at == null ? "No moment chosen" : [clock(at * t.stepS), ...values.map(([k, v]) => `${k} ${v}`), stutterLine].filter(Boolean).join(", ");

  return (
    <figure className="timeline">
      <div className="timeline-now">
        {at == null ? (
          <span className="muted">Point at the graph to see what was going on at that moment.</span>
        ) : (
          <>
            <span className="mono">{clock(at * t.stepS)}</span>
            {values.map(([label, value]) => (
              <span key={label}>
                <span className="mono">{value}</span> <span className="muted">{label}</span>
              </span>
            ))}
            {stutterLine && <span className="c-warn">{stutterLine}</span>}
          </>
        )}
      </div>
      <div
        className="timeline-plot"
        role="slider"
        tabIndex={0}
        aria-label="Moment in the session"
        aria-valuemin={0}
        aria-valuemax={n - 1}
        aria-valuenow={at ?? 0}
        aria-valuetext={spoken}
        onKeyDown={onKey}
        onBlur={() => setAt(null)}
      >
        <svg viewBox={`0 0 ${W} ${height}`} aria-hidden="true" onPointerMove={onPointer} onPointerDown={onPointer} onPointerLeave={() => setAt(null)}>
          {/* Catches the pointer between the lines too. */}
          <rect width={W} height={height} fill="transparent" />
          {drawing.parts}
          {timeTicks(totalS).map((s) => (
            <text key={s} x={drawing.xOfTime(s)} y={height - 6} textAnchor={s === 0 ? "start" : totalS - s < totalS * 0.04 ? "end" : "middle"}>
              {clock(s)}
            </text>
          ))}
          {at != null && <line x1={drawing.x(at)} x2={drawing.x(at)} y1={TITLE} y2={drawing.bottom} className="now" />}
        </svg>
      </div>
      <figcaption>
        {drawing.twoLines && (
          <>
            <span className="key a" /> GPU <span className="key b" /> CPU
          </>
        )}
        {drawing.hasFps && (
          <>
            {drawing.twoLines && " · "}
            Faint strokes reach down to the slowest frame.
            {t.stutters.length > 0 && (t.stutters.length < stutters ? ` Marks below: the ${t.stutters.length} longest stutters.` : " Marks below: stutters.")}
          </>
        )}
      </figcaption>
    </figure>
  );
}
