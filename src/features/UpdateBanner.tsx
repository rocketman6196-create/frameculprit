import { useState } from "react";
import type { UpdateStatus } from "../bindings/UpdateStatus";
import { installUpdate } from "../lib/backend";
import { CloseIcon } from "../ui/icons";
import { errorText } from "../lib/errors";

/** A downloaded update, ready to install. Hidden while a game runs: FrameCulprit never restarts mid-game. */
export function UpdateBanner({ update, gameRunning }: { update: UpdateStatus; gameRunning: boolean }) {
  const [dismissed, setDismissed] = useState<string | null>(null);
  const [installing, setInstalling] = useState(false);
  const [error, setError] = useState<string | null>(null);

  if (update.state !== "ready" || gameRunning || !update.version || dismissed === update.version) return null;

  const install = () => {
    setInstalling(true);
    setError(null);
    // On success FrameCulprit closes and the installer starts the new version.
    installUpdate().catch((e) => {
      setInstalling(false);
      setError(errorText(e));
    });
  };

  return (
    <div className="banner info" role="status">
      <div className="grow">
        <strong>FrameCulprit {update.version} is ready.</strong> Restarting takes a few seconds; your settings and history
        stay.
        {error && <span className="c-warn" role="alert"> {error}</span>}
      </div>
      <button type="button" className="btn small primary" disabled={installing} onClick={install}>
        {installing ? "Restarting…" : "Restart to update"}
      </button>
      <button
        type="button"
        className="icon-btn small"
        aria-label="Later"
        title="Later"
        onClick={() => setDismissed(update.version)}
      >
        <CloseIcon />
      </button>
    </div>
  );
}
