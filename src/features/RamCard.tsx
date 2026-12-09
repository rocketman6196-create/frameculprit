import type { RamView } from "../bindings/RamView";
import { EXPLAIN } from "../lib/explain";
import { gb, installedGb, pct } from "../lib/format";
import { AnimatedNumber } from "../ui/AnimatedNumber";
import { StackedBar, type Segment } from "../ui/bars";
import { hint } from "../ui/hint";
import { Card, CardHead, Pill, Tile } from "../ui/primitives";

export function RamCard({ ram }: { ram: RamView }) {
  const installed = installedGb(ram.totalMb);
  const sub = [installed, ram.kind, ram.modules ? `${ram.modules} stick${ram.modules > 1 ? "s" : ""}` : null]
    .filter(Boolean)
    .join(" · ");

  const segments: Segment[] = [
    { key: "game", label: "Game", value: ram.gameMb ?? 0, color: "var(--accent)", text: ram.gameMb == null ? "—" : `${gb(ram.gameMb)} GB` },
    { key: "apps", label: "Apps", value: ram.appsMb, color: "var(--apps)", text: `${gb(ram.appsMb)} GB` },
    { key: "windows", label: "Windows", value: ram.windowsMb, color: "var(--muted)", text: `${gb(ram.windowsMb)} GB` },
  ];

  const pressure = ram.usedPct >= 90 || ram.pagingActive ? (ram.usedPct >= 95 ? "hot" : "warm") : "normal";

  return (
    <Card>
      <CardHead label="System RAM" sub={sub} right={<Pill status={pressure} />} />

      <div className="headline">
        <div {...hint(EXPLAIN.ramUsed)}>
          <AnimatedNumber value={ram.usedMb / 1024} decimals={1} className="big" />
          <span className="unit">GB used</span>
        </div>
        <div className="peak">
          of <span className="mono">{installed}</span>
          <br />
          <span className="mono">{pct(ram.usedPct)}%</span>
        </div>
      </div>

      <StackedBar segments={segments} total={ram.totalMb} explain={EXPLAIN.ramSplit} />

      <div className="tiles">
        <Tile
          label="Speed"
          value={ram.speedMts ?? "—"}
          unit={ram.speedMts ? "MT/s" : undefined}
          caption={
            ram.channelMode
              ? ram.channelModeInferred
                ? `Likely ${ram.channelMode.replace("-channel", "").toLowerCase()}`
                : ram.channelMode
              : "Unknown"
          }
          explain={`${EXPLAIN.ramSpeed} ${EXPLAIN.channel}`}
        />
        <Tile label="Free" value={gb(ram.freeMb)} unit="GB" caption="Available" explain={EXPLAIN.ramFree} />
        <Tile
          label="Paging"
          value={ram.pagingActive ? (ram.pagingMbS ?? 0).toFixed(1) : "None"}
          unit={ram.pagingActive ? "MB/s" : undefined}
          caption={ram.pagingActive ? "RAM ran short" : "No swapping"}
          tone={ram.pagingActive ? "warn" : null}
          explain={EXPLAIN.paging}
        />
      </div>
    </Card>
  );
}
