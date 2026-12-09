import type { ReactNode } from "react";
import type { Status } from "../bindings/Status";
import { hint } from "./hint";

export function Card({ className, children }: { className?: string; children: ReactNode }) {
  return <section className={`card ${className ?? ""}`}>{children}</section>;
}

export function CardHead({ label, sub, right }: { label: string; sub?: ReactNode; right?: ReactNode }) {
  return (
    <header className="card-head">
      <div>
        <div className="label">{label}</div>
        {sub != null && <div className="sub">{sub}</div>}
      </div>
      {right}
    </header>
  );
}

const STATUS_LABEL: Record<Status, string> = { normal: "Normal", warm: "Warm", hot: "Hot" };

/** Status always carries a text label so it never depends on color alone. */
export function Pill({ status, idleLabel = "No data" }: { status: Status | null; idleLabel?: string }) {
  if (!status) return <span className="pill idle">{idleLabel}</span>;
  return <span className={`pill ${status}`}>{STATUS_LABEL[status]}</span>;
}

type TileProps = {
  label: string;
  value: ReactNode;
  unit?: string;
  caption?: ReactNode;
  explain: string;
  tone?: "warn" | "hot" | null;
};

export function Tile({ label, value, unit, caption, explain, tone }: TileProps) {
  return (
    <div className="tile" {...hint(explain)}>
      <div className="tile-label">{label}</div>
      <div className={`tile-value ${tone ? `c-${tone}` : ""}`}>
        {value}
        {unit && <small>{unit}</small>}
      </div>
      {caption != null && <div className="tile-caption">{caption}</div>}
    </div>
  );
}
