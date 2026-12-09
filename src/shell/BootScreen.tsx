import { useState } from "react";
import { openLogsFolder } from "../lib/backend";
import { boot } from "../lib/boot";
import { reported } from "../lib/errors";
import type { Boot } from "../lib/store";
import { Logo } from "../ui/icons";

/** What the window shows until the real settings and the live data have arrived, or when they couldn't. */
export function BootScreen({ state }: { state: Exclude<Boot, { status: "ready" }> }) {
  const [copied, setCopied] = useState(false);

  if (state.status === "loading") {
    return (
      <div className="boot" role="status" aria-live="polite">
        <Logo />
        <p className="boot-title">Starting FrameCulprit…</p>
      </div>
    );
  }

  return (
    <div className="boot" role="alert">
      <Logo />
      <h1 className="boot-title">FrameCulprit couldn't start</h1>
      <p>
        The window couldn't load your settings, so it has stopped here rather than carry on with the wrong ones.
        Nothing has been changed. Try again; if it keeps failing, the log file says why.
      </p>
      <p className="boot-error">{state.error}</p>
      <div className="boot-actions">
        <button type="button" className="btn primary" autoFocus onClick={() => void boot()}>
          Try again
        </button>
        <button type="button" className="btn" onClick={() => openLogsFolder().catch(reported)}>
          Open logs
        </button>
        <button
          type="button"
          className="btn"
          onClick={() =>
            navigator.clipboard
              .writeText(`FrameCulprit couldn't start: ${state.error}`)
              .then(() => setCopied(true))
              .catch(() => setCopied(false))
          }
        >
          {copied ? "Copied" : "Copy details"}
        </button>
      </div>
    </div>
  );
}
