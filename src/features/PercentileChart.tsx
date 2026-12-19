/** Frame rate at each percentile of frames, for two runs: the A/B view of how smooth each one was. */

// Must match `session::PCT_POINTS`.
const POINTS = [0.01, 0.05, 0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9, 0.95, 0.97, 0.99, 0.995, 0.999] as const;
const TICKS: [number, string][] = [
  [0.5, "Median"],
  [0.9, "90%"],
  [0.99, "1% low"],
  [0.999, "0.1% low"],
];

const W = 600;
const H = 200;
const PAD = { l: 44, r: 12, t: 12, b: 28 };

/** Spreads the tail out: the interesting part is 90–99.9%, so x is −log10(1 − p). */
function xOf(p: number): number {
  const lo = -Math.log10(1 - POINTS[0]);
  const hi = -Math.log10(1 - POINTS[POINTS.length - 1]!);
  return PAD.l + ((-Math.log10(1 - p) - lo) / (hi - lo)) * (W - PAD.l - PAD.r);
}

export function PercentileChart({ a, b, aLabel, bLabel }: { a: number[]; b: number[]; aLabel: string; bLabel: string }) {
  if (a.length !== POINTS.length || b.length !== POINTS.length) return null;
  const fpsA = a.map((ms) => 1000 / ms);
  const fpsB = b.map((ms) => 1000 / ms);
  const all = [...fpsA, ...fpsB];
  const max = Math.max(...all) * 1.05;
  const min = Math.min(...all) * 0.85;
  const yOf = (fps: number) => PAD.t + (1 - (fps - min) / (max - min)) * (H - PAD.t - PAD.b);
  // Both runs have a value for every point (checked above).
  const path = (fps: number[]) => POINTS.map((p, i) => `${i ? "L" : "M"}${xOf(p).toFixed(1)},${yOf(fps[i] ?? min).toFixed(1)}`).join("");
  const grid = [0.1, 0.4, 0.7, 1].map((f) => Math.round(min + (max / 1.05 - min) * f));

  return (
    <figure className="pct-chart">
      <svg viewBox={`0 0 ${W} ${H}`} role="img" aria-label={`Frame rate by percentile: ${aLabel} against ${bLabel}`}>
        {grid.map((v) => (
          <g key={v}>
            <line x1={PAD.l} x2={W - PAD.r} y1={yOf(v)} y2={yOf(v)} className="grid" />
            <text x={PAD.l - 6} y={yOf(v) + 4} textAnchor="end">
              {v}
            </text>
          </g>
        ))}
        {TICKS.map(([p, label], i) => (
          <text key={p} x={xOf(p)} y={H - 8} textAnchor={i === TICKS.length - 1 ? "end" : "middle"}>
            {label}
          </text>
        ))}
        <path d={path(fpsB)} className="line b" />
        <path d={path(fpsA)} className="line a" />
      </svg>
      <figcaption>
        <span className="key a" /> {aLabel} <span className="key b" /> {bLabel} · FPS that this share of frames reached or beat. Higher and flatter is smoother.
      </figcaption>
    </figure>
  );
}
