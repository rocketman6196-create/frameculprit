import { useState } from "react";
import type { UpdateStatus } from "../bindings/UpdateStatus";
import { checkForUpdates, getDiagnostics, installUpdate, openLink, openLogsFolder } from "../lib/backend";
import { errorText, reported } from "../lib/errors";
import { DASH } from "../lib/format";
import { useStore } from "../lib/store";
import { updateText } from "../lib/update";
import { ToggleRow } from "../ui/controls";
import { Section } from "../ui/states";

/** Settings → About: version and updates, links, and what a bug report needs. */
export function AboutSection({
  status,
  checkUpdates,
  onCheckUpdatesChange,
}: {
  status: UpdateStatus | null;
  checkUpdates: boolean;
  onCheckUpdatesChange: (on: boolean) => void;
}) {
  const links = useStore((s) => s.links);
  const [copied, setCopied] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const busy = status?.state === "checking" || status?.state === "downloading";
  const fail = (e: unknown) => setError(errorText(e));
  const run = (p: Promise<unknown>) => {
    setError(null);
    p.catch(fail);
  };

  const copyDiagnostics = () =>
    run(
      getDiagnostics()
        .then((text) => navigator.clipboard.writeText(text))
        .then(() => {
          setCopied(true);
          setTimeout(() => setCopied(false), 2000);
        }),
    );

  return (
    <>
      <Section title="FrameCulprit">
        <dl className="status-list">
          <dt>Version</dt>
          <dd className="mono">{status?.current ?? DASH}</dd>
          <dt>Updates</dt>
          <dd>
            <span role="status">{status ? updateText(status, Date.now()) : DASH}</span>{" "}
            {status?.state === "ready" ? (
              <button type="button" className="fix-link" onClick={() => run(installUpdate())}>
                Restart to update →
              </button>
            ) : (
              <button type="button" className="fix-link" disabled={busy} onClick={() => run(checkForUpdates())}>
                Check now →
              </button>
            )}
          </dd>
        </dl>
        <ToggleRow title="Check for updates automatically" checked={checkUpdates} onChange={onCheckUpdatesChange}>
          Once a day, FrameCulprit asks GitHub whether there's a new version and downloads it in the background. It only
          installs when you click, and never while a game runs. Nothing about you or your PC is sent.
        </ToggleRow>
        <div className="button-row">
          {links.includes("website") && (
            <button type="button" className="btn small" onClick={() => openLink("website").catch(reported)}>
              Website
            </button>
          )}
          {links.includes("releases") && (
            <button type="button" className="btn small" onClick={() => openLink("releases").catch(reported)}>
              What's new
            </button>
          )}
        </div>
        <p className="muted">FrameCulprit is free: no account, no ads.</p>
      </Section>

      <Section
        title="Report a problem"
        about="Paste the diagnostics into your report. They list versions, hardware and permissions, and the last crash if there was one, but not your name or files."
      >
        <div className="button-row">
          <button type="button" className="btn small" onClick={copyDiagnostics}>
            {copied ? "Copied" : "Copy diagnostics"}
          </button>
          {links.includes("issues") && (
            <button type="button" className="btn small" onClick={() => openLink("issues").catch(reported)}>
              Report a problem
            </button>
          )}
          <button type="button" className="btn small" onClick={() => openLogsFolder().catch(reported)}>
            Open logs folder
          </button>
        </div>
        {error && (
          <p className="c-warn" role="alert">
            {error}
          </p>
        )}
        <p className="muted">Third-party licences are in THIRD-PARTY-LICENSES.txt in the install folder.</p>
      </Section>
    </>
  );
}
