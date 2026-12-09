import type { EnvInfo } from "../bindings/EnvInfo";
import type { GpuView } from "../bindings/GpuView";
import type { TempUnit } from "../bindings/TempUnit";
import { EXPLAIN, MISSING_TEXT } from "../lib/explain";
import { gb, pct, shortGpuName, tempShort } from "../lib/format";
import { hint } from "../ui/hint";
import { Card, CardHead, Pill, Tile } from "../ui/primitives";
import { SkeletonCard } from "./CpuCard";
import { TempHeadline } from "./TempHeadline";

export function GpuCard({ gpu, env, unit }: { gpu: GpuView | null; env: EnvInfo | null; unit: TempUnit }) {
  if (!gpu) {
    if (env?.sensors === "unavailable") {
      return (
        <Card>
          <CardHead label="GPU" sub="Sensor helper not running" right={<Pill status={null} />} />
          <div className="placeholder">{env.sensorsMessage ?? "GPU sensors are unavailable."}</div>
        </Card>
      );
    }
    return <SkeletonCard label="GPU" />;
  }

  const vramTotal = gpu.vramTotalMb == null ? "GB" : `/ ${Math.round(gpu.vramTotalMb / 1024)} GB`;
  const hotspotTone = gpu.hotspotStatus === "hot" ? "hot" : gpu.hotspotStatus === "warm" ? "warn" : null;

  return (
    <Card>
      <CardHead label="GPU" sub={shortGpuName(gpu.name)} right={<Pill status={gpu.tempStatus} />} />

      <TempHeadline
        temp={gpu.tempC}
        peakC={gpu.tempPeakC}
        status={gpu.tempStatus}
        throttleC={gpu.throttleC}
        throttleMeasured={false}
        unit={unit}
        explain={EXPLAIN.gpuTemp}
      />

      <div className="tiles">
        <Tile
          label="Load"
          value={pct(gpu.loadPct.value)}
          unit="%"
          caption={gpu.clockMhz == null ? "Core" : `${Math.round(gpu.clockMhz)} MHz`}
          explain={gpu.loadPct.missing ? MISSING_TEXT[gpu.loadPct.missing] : EXPLAIN.gpuLoad}
        />
        <Tile
          label="Hotspot"
          value={tempShort(gpu.hotspotC.value, unit)}
          caption={gpu.hotspotStatus === "warm" ? "Warm" : gpu.hotspotStatus === "hot" ? "Hot" : "Hottest spot"}
          tone={hotspotTone}
          explain={gpu.hotspotC.missing ? MISSING_TEXT[gpu.hotspotC.missing] : EXPLAIN.hotspot}
        />
        <Tile label="VRAM" value={gb(gpu.vramUsedMb)} unit={vramTotal} caption="In use" explain={EXPLAIN.vram} />
      </div>

      {gpu.idleCard && (
        <div className="note c-warn" {...hint(EXPLAIN.idleCard)}>
          Running on integrated graphics. {shortGpuName(gpu.idleCard)} is idle.
        </div>
      )}
    </Card>
  );
}
