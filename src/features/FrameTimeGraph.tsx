import { useEffect, useRef, useState } from "react";
import type { StutterMark } from "../bindings/StutterMark";
import { EXPLAIN } from "../lib/explain";
import { GRAPH_WINDOW_MS, columns, frameBuffer, niceScale, onFrames, type Column } from "../lib/frames";
import { causeLabel, stutterHint } from "../lib/verdict";
import { hint } from "../ui/hint";
import { Card, CardHead } from "../ui/primitives";

/** The graph fills its card (the row is as tall as the verdict next to it), but never below this. */
const MIN_HEIGHT = 200;
const PAD = { left: 40, right: 8, top: 30, bottom: 22 };
// Chips with a cause are about 170 px wide.
const CHIP_MIN_GAP = 170;
const MAX_CHIPS = 5;

type Chip = { x: number; mark: StutterMark };
type Hover = { x: number; y: number; text: string; flip: boolean } | null;

/** Last 60 s of frame times, with dashed markers on stutter spikes. Pro mode only. */
export function FrameTimeGraph({ live }: { live: boolean }) {
  const wrapRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const colsRef = useRef<(Column | null)[]>([]);
  const latestRef = useRef(0);
  const heightRef = useRef(MIN_HEIGHT);
  const [chips, setChips] = useState<Chip[]>([]);
  const [hover, setHover] = useState<Hover>(null);
  const [hasData, setHasData] = useState(frameBuffer.length > 0);

  useEffect(() => {
    let frame = 0;
    const schedule = () => {
      if (frame || document.hidden) return;
      frame = requestAnimationFrame(() => {
        frame = 0;
        draw();
      });
    };

    const draw = () => {
      const wrap = wrapRef.current;
      const canvas = canvasRef.current;
      if (!wrap || !canvas) return;
      const width = wrap.clientWidth;
      const height = Math.max(MIN_HEIGHT, wrap.clientHeight);
      heightRef.current = height;
      const dpr = window.devicePixelRatio || 1;
      if (canvas.width !== Math.round(width * dpr) || canvas.height !== Math.round(height * dpr)) {
        canvas.width = Math.round(width * dpr);
        canvas.height = Math.round(height * dpr);
        canvas.style.width = `${width}px`;
        canvas.style.height = `${height}px`;
      }
      const ctx = canvas.getContext("2d");
      if (!ctx) return;
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      ctx.clearRect(0, 0, width, height);

      const css = getComputedStyle(document.documentElement);
      const color = (name: string) => css.getPropertyValue(name).trim();
      const plotW = Math.max(1, Math.floor(width - PAD.left - PAD.right));
      const plotH = height - PAD.top - PAD.bottom;
      const latest = frameBuffer.latest();
      setHasData(latest != null);

      const cols = latest == null ? [] : columns(frameBuffer, latest, plotW);
      colsRef.current = cols;
      latestRef.current = latest ?? 0;

      // Scale to typical frames with headroom; isolated spikes may run off the top (their chip has the value).
      const maxes = cols.filter((c): c is Column => c != null).map((c) => c.max).sort((a, b) => a - b);
      const means = cols.filter((c): c is Column => c != null).map((c) => c.mean).sort((a, b) => a - b);
      // Defaults while there are no frames yet.
      const p98 = maxes[Math.floor(maxes.length * 0.98)] ?? 16.7;
      const median = means[Math.floor(means.length / 2)] ?? 8;
      const { max: yMax, step } = niceScale(Math.max(p98 * 1.15, median * 3));
      const y = (ms: number) => PAD.top + plotH - (Math.min(ms, yMax) / yMax) * plotH;
      const xOf = (t: number) => PAD.left + ((t - ((latest ?? 0) - GRAPH_WINDOW_MS)) / GRAPH_WINDOW_MS) * plotW;

      // Grid and axis labels: recessive hairlines, muted text.
      ctx.font = `11px ${color("--font-mono") || "monospace"}`;
      ctx.textBaseline = "middle";
      ctx.lineWidth = 1;
      for (let v = 0; v <= yMax + 1e-6; v += step) {
        const yy = Math.round(y(v)) + 0.5;
        ctx.strokeStyle = color("--border");
        ctx.beginPath();
        ctx.moveTo(PAD.left, yy);
        ctx.lineTo(PAD.left + plotW, yy);
        ctx.stroke();
        ctx.fillStyle = color("--muted");
        ctx.textAlign = "right";
        ctx.fillText(`${Number.isInteger(v) ? v : v.toFixed(1)}`, PAD.left - 8, yy);
      }
      ctx.textAlign = "left";
      ctx.fillText("ms", 2, PAD.top - 14);
      ctx.textBaseline = "alphabetic";
      for (const s of [60, 45, 30, 15, 0]) {
        const xx = PAD.left + ((GRAPH_WINDOW_MS - s * 1000) / GRAPH_WINDOW_MS) * plotW;
        ctx.textAlign = s === 60 ? "left" : s === 0 ? "right" : "center";
        ctx.fillText(s === 0 ? "now" : `−${s}s`, xx, height - 6);
      }

      if (cols.length === 0) {
        setChips([]);
        return;
      }

      // Stutter markers first (dashed, warn color) so the frames themselves draw on top.
      const warn = color("--warn");
      ctx.strokeStyle = warn;
      ctx.lineWidth = 1;
      ctx.setLineDash([3, 3]);
      const marks = frameBuffer.stutters;
      for (const m of marks) {
        const xx = Math.round(xOf(m.tMs)) + 0.5;
        ctx.beginPath();
        ctx.moveTo(xx, PAD.top - 4);
        ctx.lineTo(xx, PAD.top + plotH);
        ctx.stroke();
      }
      ctx.setLineDash([]);

      const accent = color("--accent");
      // Min–max band: every frame, so single-frame spikes show as vertical strokes.
      ctx.fillStyle = accent;
      ctx.globalAlpha = 0.55;
      for (let i = 0; i < cols.length; i++) {
        const c = cols[i];
        if (!c) continue;
        const top = y(c.max);
        ctx.fillRect(PAD.left + i, top, 1, Math.max(1, y(c.min) - top));
      }
      // Spikes taller than the axis get a small cap so they don't read as reaching exactly the top value.
      ctx.globalAlpha = 1;
      for (let i = 0; i < cols.length; i++) {
        const c = cols[i];
        if (!c || c.max <= yMax) continue;
        ctx.beginPath();
        ctx.moveTo(PAD.left + i - 3, PAD.top + 3);
        ctx.lineTo(PAD.left + i + 3, PAD.top + 3);
        ctx.lineTo(PAD.left + i, PAD.top - 2);
        ctx.closePath();
        ctx.fill();
      }
      // Area wash under the mean line.
      ctx.globalAlpha = 0.1;
      ctx.beginPath();
      let started = false;
      let lastX = PAD.left;
      for (let i = 0; i < cols.length; i++) {
        const c = cols[i];
        if (!c) continue;
        const xx = PAD.left + i;
        if (!started) {
          ctx.moveTo(xx, y(0));
          started = true;
        }
        ctx.lineTo(xx, y(c.mean));
        lastX = xx;
      }
      ctx.lineTo(lastX, y(0));
      ctx.closePath();
      ctx.fill();
      ctx.globalAlpha = 1;

      // Mean line: 2px, round joins. Gaps in the data (game paused) break the line.
      ctx.strokeStyle = accent;
      ctx.lineWidth = 2;
      ctx.lineJoin = "round";
      ctx.lineCap = "round";
      ctx.beginPath();
      let pen = false;
      let gap = 0;
      for (let i = 0; i < cols.length; i++) {
        const c = cols[i];
        if (!c) {
          if (++gap > 3) pen = false;
          continue;
        }
        gap = 0;
        const xx = PAD.left + i;
        if (pen) ctx.lineTo(xx, y(c.mean));
        else ctx.moveTo(xx, y(c.mean));
        pen = true;
      }
      ctx.stroke();

      const placed: Chip[] = [];
      for (const m of [...marks].sort((a, b) => b.ms - a.ms)) {
        if (placed.length >= MAX_CHIPS) break;
        const xx = xOf(m.tMs);
        if (placed.every((c) => Math.abs(c.x - xx) >= CHIP_MIN_GAP)) placed.push({ x: xx, mark: m });
      }
      setChips(placed);
    };

    const unsubscribe = onFrames(schedule);
    const resize = new ResizeObserver(schedule);
    if (wrapRef.current) resize.observe(wrapRef.current);
    const onVisible = () => !document.hidden && schedule();
    document.addEventListener("visibilitychange", onVisible);
    schedule();
    return () => {
      unsubscribe();
      resize.disconnect();
      document.removeEventListener("visibilitychange", onVisible);
      cancelAnimationFrame(frame);
    };
  }, []);

  const onMove = (e: React.PointerEvent<HTMLDivElement>) => {
    const rect = e.currentTarget.getBoundingClientRect();
    const x = e.clientX - rect.left;
    const i = Math.round(x - PAD.left);
    const cols = colsRef.current;
    if (i < 0 || i >= cols.length) return setHover(null);
    // Snap to the nearest column that has frames.
    let c: Column | null = null;
    let at = i;
    for (let d = 0; d < 6 && !c; d++) {
      c = cols[i - d] ?? cols[i + d] ?? null;
      at = cols[i - d] ? i - d : i + d;
    }
    if (!c) return setHover(null);
    const ago = Math.max(0, (latestRef.current - c.t) / 1000);
    const peak = c.max > c.mean * 1.5 ? ` · worst ${c.max.toFixed(1)} ms` : "";
    setHover({
      flip: PAD.left + at > rect.width - 260,
      x: PAD.left + at,
      y: e.clientY - rect.top,
      text: `${c.mean.toFixed(1)} ms (${Math.round(1000 / c.mean)} fps)${peak} · ${ago.toFixed(0)} s ago`,
    });
  };

  return (
    <Card className="graph-card">
      <CardHead
        label="Frame time · last 60 s"
        right={
          frameBuffer.stutters.length > 0 && live ? (
            <span className="pill warm" {...hint(EXPLAIN.stutters)}>
              {frameBuffer.stutters.length} stutter{frameBuffer.stutters.length === 1 ? "" : "s"}
            </span>
          ) : undefined
        }
      />
      <div
        ref={wrapRef}
        className="graph"
        role="img"
        aria-label={EXPLAIN.graph}
        onPointerMove={onMove}
        onPointerLeave={() => setHover(null)}
      >
        <canvas ref={canvasRef} />
        {chips.map((c) => (
          <span
            key={`${c.mark.tMs}`}
            // Chips near either edge anchor on that side so they never leave the card.
            className={`stutter-chip ${c.x > (wrapRef.current?.clientWidth ?? 0) - 110 ? "end" : c.x < PAD.left + 90 ? "start" : ""}`}
            style={{ left: Math.min(Math.max(c.x, PAD.left), (wrapRef.current?.clientWidth ?? 0) - PAD.right) }}
            {...hint(stutterHint(c.mark.ms, c.mark.medianMs, c.mark.cause))}
          >
            <b>{c.mark.ms.toFixed(0)} ms</b>
            {c.mark.cause && c.mark.cause.kind !== "unknown" && <span className="chip-cause"> · {causeLabel(c.mark.cause)}</span>}
          </span>
        ))}
        {hover && (
          <>
            <span className="crosshair" style={{ left: hover.x, top: PAD.top, height: heightRef.current - PAD.top - PAD.bottom }} />
            <span
              className={`graph-tip ${hover.flip ? "flip" : ""}`}
              style={{ left: hover.x, top: Math.max(PAD.top, hover.y - 40) }}
            >
              {hover.text}
            </span>
          </>
        )}
        {!hasData && <div className="graph-empty">Frame times appear here once a game is being captured.</div>}
      </div>
    </Card>
  );
}
