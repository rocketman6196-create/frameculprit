import { AppsCard } from "../features/AppsCard";
import { DrivesCard } from "../features/DrivesCard";
import { NetworkCard } from "../features/NetworkCard";
import { useSettings, useStore } from "../lib/store";

/** Everything that isn't the game: the apps taking CPU, memory and bandwidth, the connection and the drives. */
export function BackgroundPage() {
  const snapshot = useStore((s) => s.snapshot);
  const unit = useSettings().tempUnit;
  const game = snapshot?.game?.name ?? null;

  return (
    <div className="row-background">
      <AppsCard apps={snapshot?.apps ?? null} game={game} />
      <div className="stack">
        <NetworkCard net={snapshot?.net ?? null} apps={snapshot?.apps ?? null} game={game} />
        <DrivesCard drives={snapshot?.drives ?? null} unit={unit} />
      </div>
    </div>
  );
}
