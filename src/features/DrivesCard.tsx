import type { DriveView } from "../bindings/DriveView";
import type { TempUnit } from "../bindings/TempUnit";
import { rate, size, worst } from "../lib/drives";
import { EXPLAIN } from "../lib/explain";
import { tempShort } from "../lib/format";
import { hint } from "../ui/hint";
import { Card, CardHead, Pill } from "../ui/primitives";

/** Every physical drive: temperature, read and write speed, how busy it is and how full. */
export function DrivesCard({ drives, unit }: { drives: DriveView[] | null; unit: TempUnit }) {
  const list = drives ?? [];
  return (
    <Card className="drives-card">
      <CardHead
        label="Drives"
        sub={list.length ? `${list.length} drive${list.length === 1 ? "" : "s"}` : "Looking for drives…"}
        right={<Pill status={worst(list)} idleLabel="No temps" />}
      />
      <ul className="drives">
        {list.map((d) => (
          <li key={d.number}>
            <div className="drive-head">
              <span className="drive-name" title={`Disk ${d.number}`}>
                {d.name}
              </span>
              {d.letters.length > 0 && <span className="drive-letters">{d.letters.join(" ")}</span>}
              <span
                className={`drive-temp mono ${d.tempStatus === "hot" ? "c-hot" : d.tempStatus === "warm" ? "c-warn" : ""}`}
                {...hint(
                  d.tempC != null
                    ? `${EXPLAIN.driveTemp} This one counts as hot from ${tempShort(d.hotC, unit)}.`
                    : "This drive doesn't report its temperature to Windows.",
                )}
              >
                {tempShort(d.tempC, unit)}
              </span>
            </div>
            <div className="drive-sub">
              {d.kind}
              {d.totalGb != null && d.usedGb != null && (
                <span {...hint(EXPLAIN.driveSpace)}>
                  {" "}
                  · {size(d.usedGb)} of {size(d.totalGb)} used
                </span>
              )}
            </div>
            <div className="drive-rates" {...hint(EXPLAIN.driveSpeed)}>
              <span>
                Read <b className="mono">{rate(d.readMbS)}</b>
              </span>
              <span>
                Write <b className="mono">{rate(d.writeMbS)}</b>
              </span>
              <span className="drive-busy">
                <b className="mono">{d.activePct != null ? Math.round(d.activePct) : "—"}%</b> busy
              </span>
            </div>
            <div className="drive-bar" aria-hidden="true">
              <i style={{ transform: `scaleX(${Math.min(1, (d.activePct ?? 0) / 100)})` }} />
            </div>
          </li>
        ))}
      </ul>
    </Card>
  );
}
