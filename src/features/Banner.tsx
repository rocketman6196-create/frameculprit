import type { EnvInfo } from "../bindings/EnvInfo";
import { relaunchAsAdmin } from "../lib/backend";
import { PAWNIO_INSTALL } from "../lib/explain";
import { useStore } from "../lib/store";
import { CloseIcon } from "../ui/icons";
import { reported } from "../lib/errors";

/** Explains, in one line, what is missing and how to fix it. Hidden when everything is available. */
export function Banner({ env }: { env: EnvInfo }) {
  const dismissed = useStore((s) => s.bannerDismissed);
  const dismiss = useStore((s) => s.dismissBanner);

  let body: React.ReactNode = null;
  let action: React.ReactNode = null;

  if (env.sensors === "unavailable" || env.sensors === "restarting") {
    body = (
      <>
        <strong>Sensor helper isn't running.</strong> {env.sensorsMessage ?? "Temperatures will return when it restarts."}
      </>
    );
  } else if (env.driverDisabled) {
    return null;
  } else if (!env.isAdmin) {
    body = (
      <>
        <strong>Running without admin.</strong> CPU temperature and power are hidden. Everything else works.
      </>
    );
    action = (
      <button type="button" className="btn small primary" onClick={() => relaunchAsAdmin().catch(reported)}>
        Run as admin for full sensors
      </button>
    );
  } else if (!env.pawnIoInstalled) {
    body = (
      <>
        <strong>CPU temperature needs the PawnIO driver</strong> (signed, open source). Install it with{" "}
        <code>{PAWNIO_INSTALL}</code>, then restart FrameCulprit.
      </>
    );
    action = (
      <button type="button" className="btn small" onClick={() => navigator.clipboard?.writeText(PAWNIO_INSTALL)}>
        Copy command
      </button>
    );
  }

  if (!body || dismissed) return null;

  return (
    <div className="banner" role="status">
      <div className="grow">{body}</div>
      {action}
      <button type="button" className="icon-btn small" aria-label="Dismiss" onClick={dismiss}>
        <CloseIcon />
      </button>
    </div>
  );
}
