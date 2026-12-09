import { useEffect, useRef } from "react";
import { DASH } from "../lib/format";

type Props = {
  value: number | null | undefined;
  decimals?: number;
  /** Reserve width for this many characters so neighbours never shift as digits change. */
  width?: number;
  className?: string;
};

const DURATION = 300;
const reduceMotion = window.matchMedia("(prefers-reduced-motion: reduce)").matches;

/**
 * Tweens between values with requestAnimationFrame, writing straight to the DOM so React doesn't
 * re-render 60 times a second. When the displayed text wouldn't change (a temperature moving 0.3°),
 * no frames are drawn at all; this keeps FrameCulprit's own GPU and CPU use near zero.
 */
export function AnimatedNumber({ value, decimals = 0, width, className }: Props) {
  const ref = useRef<HTMLSpanElement>(null);
  const shown = useRef<number | null>(null);
  const frame = useRef(0);

  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    cancelAnimationFrame(frame.current);

    if (value == null || !Number.isFinite(value)) {
      shown.current = null;
      el.textContent = DASH;
      return;
    }

    const from = shown.current;
    const text = value.toFixed(decimals);
    if (from != null && from.toFixed(decimals) === text) {
      shown.current = value;
      return;
    }
    if (from == null || reduceMotion || document.hidden) {
      shown.current = value;
      el.textContent = text;
      return;
    }

    const start = performance.now();
    const step = (now: number) => {
      // rAF timestamps are frame start times and can be earlier than `start`; clamp so the tween never
      // extrapolates past its endpoints.
      const t = Math.min(1, Math.max(0, (now - start) / DURATION));
      const eased = 1 - Math.pow(1 - t, 3);
      const v = t < 1 ? from + (value - from) * eased : value;
      shown.current = v;
      const next = v.toFixed(decimals);
      if (el.textContent !== next) el.textContent = next;
      if (t < 1) frame.current = requestAnimationFrame(step);
    };
    frame.current = requestAnimationFrame(step);
    return () => cancelAnimationFrame(frame.current);
  }, [value, decimals]);

  return (
    <span
      ref={ref}
      className={className}
      style={width ? { display: "inline-block", minWidth: `${width}ch` } : undefined}
    >
      {value == null || !Number.isFinite(value) ? DASH : value.toFixed(decimals)}
    </span>
  );
}
