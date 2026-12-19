import { useEffect, useState } from "react";
import type { SetupCheck } from "../bindings/SetupCheck";
import { openSettingsPage } from "../lib/backend";
import { refreshSetup } from "../lib/boot";
import { reported } from "../lib/errors";
import { when } from "../lib/sessions";
import { STATUS_LABEL, STATUS_PILL, groupChecks, setupSummary } from "../lib/setup";
import { useStore } from "../lib/store";
import { EmptyState, ErrorState, Skeleton } from "../ui/states";
import { CheckIcon } from "../ui/icons";

function CheckRow({ check }: { check: SetupCheck }) {
  return (
    <li className={`setup-check ${check.status}`}>
      <div className="setup-check-head">
        <span className={`pill ${STATUS_PILL[check.status]}`}>{STATUS_LABEL[check.status]}</span>
        <b>{check.title}</b>
        <span className="setup-area">{check.area}</span>
      </div>
      {check.status === "ok" ? (
        <p className="muted">{check.detail}</p>
      ) : (
        <>
          <p>{check.detail}</p>
          {check.fix && (
            <p className="setup-fix">
              <span className="label">How</span> {check.fix}
            </p>
          )}
          {check.page && (
            <div>
              <button type="button" className="btn small" onClick={() => openSettingsPage(check.page!).catch(reported)}>
                Open in Windows Settings
              </button>
            </div>
          )}
        </>
      )}
    </li>
  );
}

/** Settings outside the game that cost frame rate, and how to change them. FrameCulprit only reads them. */
export function CheckPage() {
  const report = useStore((s) => s.setup);
  const error = useStore((s) => s.setupError);
  const [running, setRunning] = useState(false);
  const [showOk, setShowOk] = useState(false);

  const recheck = () => {
    setRunning(true);
    void refreshSetup().finally(() => setRunning(false));
  };

  // Check again each time the page opens: the user may have just changed something in Windows.
  useEffect(recheck, []);

  if (!report) {
    return error ? (
      <ErrorState title="The PC check couldn't run" error={error} onRetry={recheck} busy={running} />
    ) : (
      <Skeleton rows={5} tall label="Checking your PC…" />
    );
  }

  const groups = groupChecks(report.checks);
  const allOk = groups.every((g) => g.status === "ok");

  return (
    <>
      <div className="toolbar">
        <span className="check-summary" role="status">
          <b>{setupSummary(report)}</b> · checked {when(report.ranAtMs).toLowerCase()}
        </span>
        <span className="grow" />
        <button type="button" className="btn small" disabled={running} onClick={recheck}>
          {running ? "Checking…" : "Check again"}
        </button>
      </div>

      {error && (
        <p className="c-warn" role="alert">
          The last check didn't finish, so this is the one before it. {error}
        </p>
      )}

      {allOk && (
        <EmptyState title="Nothing to fix" icon={<CheckIcon />}>
          Every setting FrameCulprit checks is the way it should be for games. The list is below if you want to see it.
        </EmptyState>
      )}

      {groups.map((g) => {
        const collapsed = g.status === "ok" && !showOk;
        return (
          <section key={g.status} className="setup-group">
            <div className="setup-group-head">
              <h2 className="label">
                {g.heading} ({g.checks.length})
              </h2>
              {g.status === "ok" && (
                <button type="button" className="fix-link" aria-expanded={showOk} onClick={() => setShowOk(!showOk)}>
                  {showOk ? "Hide" : "Show"}
                </button>
              )}
            </div>
            {!collapsed && (
              <ul className="setup-list">
                {g.checks.map((c) => (
                  <CheckRow key={c.id} check={c} />
                ))}
              </ul>
            )}
          </section>
        );
      })}
    </>
  );
}
