import { useRef, useState, type KeyboardEvent, type PointerEvent } from "react";
import type { CurvePoint } from "../bindings/CurvePoint";
import type { TempUnit } from "../bindings/TempUnit";
import { tempShort } from "../lib/format";
import { AXIS_C, addPoint, curvePct, movePoint, removePoint } from "../lib/tuning";

const W = 320;
const H = 168;
const PAD = { l: 34, r: 10, t: 10, b: 22 };
const x = (c: number) => PAD.l + ((c - AXIS_C[0]) / (AXIS_C[1] - AXIS_C[0])) * (W - PAD.l - PAD.r);
const y = (pct: number) => PAD.t + (1 - pct / 100) * (H - PAD.t - PAD.b);

type Props = {
  points: CurvePoint[];
  onChange: (points: CurvePoint[]) => void;
  /** The temperature the curve follows, now. */
  nowC: number | null;
  minPct: number;
  criticalC: number;
  unit: TempUnit;
  label: string;
  disabled?: boolean;
};

/**
 * Temperature → fan speed. Drag a point, or focus it and use the arrow keys; double-click the chart to add a point
 * and a point to remove it. The dashed line is the floor; past the red line the fan runs at 100%.
 */
export function FanCurveEditor({ points, onChange, nowC, minPct, criticalC, unit, label, disabled }: Props) {
  const svg = useRef<SVGSVGElement>(null);
  const [active, setActive] = useState<number | null>(null);
  const dragging = useRef<number | null>(null);

  const toData = (e: { clientX: number; clientY: number }) => {
    const m = svg.current?.getScreenCTM();
    if (!m) return null;
    const p = new DOMPoint(e.clientX, e.clientY).matrixTransform(m.inverse());
    const c = AXIS_C[0] + ((p.x - PAD.l) / (W - PAD.l - PAD.r)) * (AXIS_C[1] - AXIS_C[0]);
    const pct = (1 - (p.y - PAD.t) / (H - PAD.t - PAD.b)) * 100;
    return { c, pct };
  };

  const onPointerDown = (i: number) => (e: PointerEvent<SVGCircleElement>) => {
    if (disabled) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    dragging.current = i;
    setActive(i);
  };
  const onPointerMove = (e: PointerEvent<SVGSVGElement>) => {
    const i = dragging.current;
    const d = i != null ? toData(e) : null;
    if (i != null && d) onChange(movePoint(points, i, d.c, d.pct));
  };
  const onPointerUp = () => {
    dragging.current = null;
  };
  const onKey = (i: number) => (e: KeyboardEvent<SVGCircleElement>) => {
    if (disabled) return;
    const step = e.shiftKey ? 5 : 1;
    const p = points[i];
    if (!p) return;
    const moves: Record<string, [number, number]> = {
      ArrowLeft: [-step, 0],
      ArrowRight: [step, 0],
      ArrowUp: [0, step],
      ArrowDown: [0, -step],
    };
    const move = moves[e.key];
    if (move) {
      e.preventDefault();
      onChange(movePoint(points, i, p.tempC + move[0], p.pct + move[1]));
    } else if (e.key === "Delete" || e.key === "Backspace") {
      e.preventDefault();
      onChange(removePoint(points, i));
      setActive(null);
    }
  };

  const path = [
    `M ${x(AXIS_C[0])} ${y(points[0]?.pct ?? 100)}`,
    ...points.map((p) => `L ${x(p.tempC)} ${y(p.pct)}`),
    `L ${x(AXIS_C[1])} ${y(points[points.length - 1]?.pct ?? 100)}`,
  ].join(" ");
  const nowPct = nowC != null ? (nowC >= criticalC ? 100 : Math.max(minPct, curvePct(points, nowC))) : null;
  const shown = active != null ? points[active] : null;

  return (
    <div className="curve">
      <svg
        ref={svg}
        viewBox={`0 0 ${W} ${H}`}
        role="group"
        aria-label={label}
        onPointerMove={onPointerMove}
        onPointerUp={onPointerUp}
        onPointerCancel={onPointerUp}
        onDoubleClick={(e) => {
          if (disabled || e.target !== e.currentTarget) return;
          const d = toData(e);
          if (d) onChange(addPoint(points, d.c));
        }}
      >
        {[20, 40, 60, 80, 100].map((c) => (
          <g key={c}>
            <line className="curve-grid" x1={x(c)} x2={x(c)} y1={PAD.t} y2={H - PAD.b} />
            <text className="curve-axis" x={x(c)} y={H - 6} textAnchor="middle">
              {tempShort(c, unit)}
            </text>
          </g>
        ))}
        {[0, 50, 100].map((p) => (
          <g key={p}>
            <line className="curve-grid" x1={PAD.l} x2={W - PAD.r} y1={y(p)} y2={y(p)} />
            <text className="curve-axis" x={PAD.l - 6} y={y(p) + 4} textAnchor="end">
              {p}%
            </text>
          </g>
        ))}
        {minPct > 0 && <line className="curve-floor" x1={PAD.l} x2={W - PAD.r} y1={y(minPct)} y2={y(minPct)} />}
        {criticalC <= AXIS_C[1] && <line className="curve-critical" x1={x(criticalC)} x2={x(criticalC)} y1={PAD.t} y2={H - PAD.b} />}
        <path className="curve-line" d={path} />
        {nowC != null && nowPct != null && nowC >= AXIS_C[0] && nowC <= AXIS_C[1] && (
          <g className="curve-now">
            <line x1={x(nowC)} x2={x(nowC)} y1={PAD.t} y2={H - PAD.b} />
            <circle cx={x(nowC)} cy={y(nowPct)} r={3.5} />
          </g>
        )}
        {points.map((p, i) => (
          <circle
            key={i}
            className={`curve-point ${active === i ? "active" : ""}`}
            cx={x(p.tempC)}
            cy={y(p.pct)}
            r={7}
            tabIndex={disabled ? -1 : 0}
            role="slider"
            aria-label={`Point ${i + 1}`}
            aria-valuetext={`${tempShort(p.tempC, unit)}: ${p.pct}%`}
            aria-valuenow={p.pct}
            onPointerDown={onPointerDown(i)}
            onFocus={() => setActive(i)}
            onBlur={() => setActive((a) => (a === i ? null : a))}
            onKeyDown={onKey(i)}
            onDoubleClick={(e) => {
              e.stopPropagation();
              if (!disabled) onChange(removePoint(points, i));
            }}
          />
        ))}
      </svg>
      <div className="curve-caption">
        {shown ? (
          <span className="mono">
            {tempShort(shown.tempC, unit)} → {shown.pct}%
          </span>
        ) : nowC != null && nowPct != null ? (
          <span>
            Now <span className="mono">{tempShort(nowC, unit)}</span> → <span className="mono">{Math.round(nowPct)}%</span>
          </span>
        ) : (
          <span>No temperature to follow yet: the fan stays on Auto.</span>
        )}
        <span className="muted">Drag points · double-click to add or remove</span>
      </div>
    </div>
  );
}
