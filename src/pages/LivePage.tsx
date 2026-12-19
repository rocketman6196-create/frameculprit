import { BottleneckCard } from "../features/BottleneckCard";
import { CpuCard, SkeletonCard } from "../features/CpuCard";
import { DlssCard } from "../features/DlssCard";
import { FrameTimeGraph } from "../features/FrameTimeGraph";
import { FramesCard } from "../features/FramesCard";
import { GpuCard } from "../features/GpuCard";
import { RamCard } from "../features/RamCard";
import { useSettings, useStore } from "../lib/store";

/** What the game and the hardware are doing right now, and what is holding the frame rate back. */
export function LivePage() {
  const snapshot = useStore((s) => s.snapshot);
  const unit = useSettings().tempUnit;

  return (
    <>
      {/* First what you came for: the frame rate, and what is holding it back. */}
      <div className="live-top">
        <FramesCard
          frames={snapshot?.frames ?? null}
          env={snapshot?.env ?? null}
          overlayBlocked={snapshot?.overlay.blockedByExclusive ?? false}
          widgetInstalled={snapshot?.overlay.widgetInstalled ?? false}
          capReminder={snapshot?.session.capReminder ?? null}
        />
        <BottleneckCard verdict={snapshot?.verdict ?? null} game={snapshot?.game ?? null} />
      </div>
      <div className="live-hw">
        <CpuCard cpu={snapshot?.cpu ?? null} unit={unit} />
        <GpuCard gpu={snapshot?.gpu ?? null} env={snapshot?.env ?? null} unit={unit} />
        {snapshot ? <RamCard ram={snapshot.ram} /> : <SkeletonCard label="System RAM" />}
      </div>
      {snapshot && <DlssCard dlss={snapshot.dlss} frames={snapshot.frames} playing={snapshot.game != null} />}
      <FrameTimeGraph live={snapshot?.frames.state === "capturing"} />
    </>
  );
}
