import { useId, useRef, useState } from "react";
import { createPortal } from "react-dom";
import type { TuningStatus } from "../bindings/TuningStatus";
import { tuningKeep, tuningRevert } from "../lib/backend";
import { settingsFromBackend } from "../lib/settings";
import { mhz } from "../lib/tuning";
import { useModal } from "../ui/useModal";
import { errorText, reported } from "../lib/errors";

/**
 * "Keep these settings?" after every tuning change. It counts down in the backend, so the change is undone on time
 * even if this window is minimised or the screen froze. Revert has focus, and Escape reverts.
 */
export function KeepDialog({ tuning }: { tuning: TuningStatus | null }) {
  if (!tuning || tuning.keepS == null) return null;
  return <KeepPrompt tuning={tuning} keepS={tuning.keepS} />;
}

function KeepPrompt({ tuning, keepS }: { tuning: TuningStatus; keepS: number }) {
  const ref = useRef<HTMLDivElement>(null);
  const revertRef = useRef<HTMLButtonElement>(null);
  const titleId = useId();
  const bodyId = useId();
  const [error, setError] = useState<string | null>(null);
  useModal(ref, { onEscape: () => void tuningRevert().catch(reported), initial: revertRef });

  const g = tuning.appliedGpu;
  const parts = [
    g.powerLimitW != null ? `${g.powerLimitW} W power limit` : null,
    g.coreOffsetMhz !== 0 ? `core ${mhz(g.coreOffsetMhz)}` : null,
    g.memOffsetMhz !== 0 ? `memory ${mhz(g.memOffsetMhz)}` : null,
    tuning.fansOn ? `fans: ${tuning.fanSet}` : "fans on Auto",
  ].filter(Boolean);

  return createPortal(
    <>
      <div className="scrim dialog-scrim" />
      <div ref={ref} tabIndex={-1} className="dialog keep-dialog" role="alertdialog" aria-modal="true" aria-labelledby={titleId} aria-describedby={bodyId}>
        <h2 id={titleId}>Keep these settings?</h2>
        <div id={bodyId} className="dialog-body">
          <p>{parts.join(" · ")}</p>
          <p>
            FrameCulprit goes back to the previous settings in <b className="mono keep-count">{keepS} s</b> unless you
            keep them. If a game crashed or the screen froze, just wait.
          </p>
          {error && (
            <p className="c-warn" role="alert">
              {error}
            </p>
          )}
        </div>
        <div className="dialog-actions">
          <button ref={revertRef} type="button" className="btn" onClick={() => tuningRevert().catch(reported)}>
            Revert now
          </button>
          <button
            type="button"
            className="btn primary"
            onClick={() =>
              tuningKeep()
                .then(settingsFromBackend)
                .catch((e) => setError(errorText(e)))
            }
          >
            Keep
          </button>
        </div>
      </div>
    </>,
    document.body,
  );
}
