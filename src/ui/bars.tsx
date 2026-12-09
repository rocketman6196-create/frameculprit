import type { Status } from "../bindings/Status";
import { barFraction, tempBarRange } from "../lib/format";
import { hint } from "./hint";

type TempBarProps = {
  tempC: number | null;
  peakC: number | null;
  throttleC: number;
  status: Status | null;
  throttleLabel: string;
  throttleExplain: string;
};

/** Temperature bar with a red tick at the throttle point and a faint notch at the session peak. */
export function TempBar({ tempC, peakC, throttleC, status, throttleLabel, throttleExplain }: TempBarProps) {
  const [min, max] = tempBarRange(throttleC);
  const fill = tempC == null ? 0 : barFraction(tempC, min, max);
  const tick = barFraction(throttleC, min, max);
  const peak = peakC == null ? null : barFraction(peakC, min, max);

  return (
    <div className="tbar">
      <span className="tbar-tick-label" style={{ left: `${tick * 100}%` }} {...hint(throttleExplain)}>
        {throttleLabel}
      </span>
      <div className="tbar-track">
        {/* scaleX is composited: no layout or repaint when the temperature moves. */}
        <div className={`tbar-fill ${status ?? "normal"}`} style={{ transform: `scaleX(${fill})` }} />
        {peak != null && <span className="tbar-peak" style={{ left: `${peak * 100}%` }} />}
      </div>
      <span className="tbar-tick" style={{ left: `${tick * 100}%` }} />
    </div>
  );
}

export type Segment = { key: string; label: string; value: number; color: string; text: string };

export function StackedBar({ segments, total, explain }: { segments: Segment[]; total: number; explain: string }) {
  const free = Math.max(0, total - segments.reduce((s, x) => s + x.value, 0));
  return (
    <div {...hint(explain)}>
      <div className="sbar" role="img" aria-label={segments.map((s) => `${s.label} ${s.text}`).join(", ")}>
        {segments.map((s) => (
          <span key={s.key} style={{ flexGrow: s.value, flexBasis: 0, background: s.color }} />
        ))}
        <span style={{ flexGrow: free, flexBasis: 0, background: "transparent" }} />
      </div>
      <div className="legend">
        {segments.map((s) => (
          <span key={s.key}>
            <i style={{ background: s.color }} />
            {s.label} <b>{s.text}</b>
          </span>
        ))}
      </div>
    </div>
  );
}
