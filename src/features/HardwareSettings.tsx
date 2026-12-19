import { useState } from "react";
import type { EnvInfo } from "../bindings/EnvInfo";
import type { Settings } from "../bindings/Settings";
import { allowFrameCapture, relaunchAsAdmin } from "../lib/backend";
import { reported } from "../lib/errors";
import { PAWNIO_INSTALL } from "../lib/explain";
import { settingsFromBackend } from "../lib/settings";
import { DASH } from "../lib/format";
import { ToggleRow } from "../ui/controls";
import { Section } from "../ui/states";

/** Settings → Hardware: the kernel driver for CPU sensors, and what FrameCulprit is allowed to read right now. */
export function HardwareSettings({
  disableDriver,
  env,
  update,
}: {
  disableDriver: boolean;
  env: EnvInfo | null;
  update: (patch: Partial<Settings>) => void;
}) {
  const [copied, setCopied] = useState(false);
  const copy = () =>
    navigator.clipboard
      .writeText(PAWNIO_INSTALL)
      .then(() => {
        setCopied(true);
        setTimeout(() => setCopied(false), 2000);
      })
      .catch(() => setCopied(false));

  return (
    <>
      <Section title="CPU sensors">
        <ToggleRow title="Use the kernel driver for CPU sensors" checked={!disableDriver} onChange={(on) => update({ disableDriver: !on })}>
          CPU temperature and power need the signed PawnIO driver. Turn this off if you'd rather not use a kernel
          driver; everything else keeps working.
        </ToggleRow>
      </Section>

      <Section title="Access right now" about="What FrameCulprit can read on this PC, and how to unlock the rest.">
        <dl className="status-list">
          <dt>Admin rights</dt>
          <dd>
            {env == null ? (
              DASH
            ) : env.isAdmin ? (
              "Yes"
            ) : (
              <>
                No ·{" "}
                <button type="button" className="fix-link" onClick={() => relaunchAsAdmin().catch(reported)}>
                  Restart as admin →
                </button>
              </>
            )}
          </dd>
          <dt>PawnIO driver</dt>
          <dd>
            {env == null ? (
              DASH
            ) : env.pawnIoInstalled ? (
              `Installed${env.pawnIoVersion ? ` (v${env.pawnIoVersion})` : ""}`
            ) : (
              <>
                Not installed · <code className="command">{PAWNIO_INSTALL}</code>{" "}
                <button type="button" className="fix-link" onClick={copy}>
                  {copied ? "Copied" : "Copy command"}
                </button>
              </>
            )}
          </dd>
          <dt>Sensor helper</dt>
          <dd>{env ? env.sensors.charAt(0).toUpperCase() + env.sensors.slice(1) : DASH}</dd>
          <dt>Frame capture</dt>
          <dd>
            {env == null ? (
              DASH
            ) : env.frameCaptureAllowed ? (
              env.isAdmin ? (
                "Allowed (running as admin)"
              ) : (
                "Allowed (Performance Log Users)"
              )
            ) : env.perfLogUsersPending ? (
              "Sign out of Windows and back in to finish"
            ) : (
              <>
                Needs permission ·{" "}
                <button type="button" className="fix-link" onClick={() => allowFrameCapture().then(settingsFromBackend).catch(reported)}>
                  Allow without admin →
                </button>
              </>
            )}
          </dd>
        </dl>
      </Section>
    </>
  );
}
