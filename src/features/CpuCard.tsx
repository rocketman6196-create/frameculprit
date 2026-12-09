import type { CpuView } from "../bindings/CpuView";
import type { TempUnit } from "../bindings/TempUnit";
import { EXPLAIN, MISSING_TEXT } from "../lib/explain";
import { DASH, ghz, pct, shortCpuName, watts } from "../lib/format";
import { Card, CardHead, Pill, Tile } from "../ui/primitives";
import { TempHeadline } from "./TempHeadline";

export function CpuCard({ cpu, unit }: { cpu: CpuView | null; unit: TempUnit }) {
  if (!cpu) return <SkeletonCard label="CPU" />;

  return (
    <Card>
      <CardHead label="CPU" sub={shortCpuName(cpu.name)} right={<Pill status={cpu.tempStatus} idleLabel="No temp" />} />

      <TempHeadline
        temp={cpu.tempC}
        peakC={cpu.tempPeakC}
        status={cpu.tempStatus}
        throttleC={cpu.throttleC}
        throttleMeasured={cpu.throttleMeasured}
        unit={unit}
        explain={EXPLAIN.cpuTemp}
      />

      <div className="tiles">
        <Tile
          label="Load"
          value={pct(cpu.loadPct)}
          unit="%"
          caption={cpu.maxCoreLoadPct == null ? DASH : `Top core ${pct(cpu.maxCoreLoadPct)}%`}
          explain={EXPLAIN.cpuLoad}
        />
        <Tile label="Clock" value={ghz(cpu.clockMhz)} unit="GHz" caption="Effective" explain={EXPLAIN.cpuClock} />
        <Tile
          label="Power"
          value={watts(cpu.powerW.value)}
          unit={cpu.powerW.value == null ? undefined : "W"}
          caption="Package"
          explain={cpu.powerW.missing ? MISSING_TEXT[cpu.powerW.missing] : EXPLAIN.cpuPower}
        />
      </div>
    </Card>
  );
}

export function SkeletonCard({ label }: { label: string }) {
  return (
    <Card>
      <CardHead label={label} sub="Reading sensors…" right={<Pill status={null} idleLabel="Starting" />} />
      <div className="placeholder">Starting…</div>
    </Card>
  );
}
