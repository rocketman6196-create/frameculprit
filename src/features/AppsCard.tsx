import { useState } from "react";
import type { AppRow } from "../bindings/AppRow";
import type { AppsView } from "../bindings/AppsView";
import { IMPACT_PILL, PROTECTION_TEXT, cpuText, gpuText, ramText } from "../lib/apps";
import { reopenClosedApps } from "../lib/backend";
import { EXPLAIN } from "../lib/explain";
import { hint } from "../ui/hint";
import { Card, CardHead } from "../ui/primitives";
import { useAppCloser, type Failure } from "./useAppCloser";
import { reported } from "../lib/errors";

/** Rows shown before "Show all". */
const COLLAPSED_ROWS = 8;

/** Row 3, Pro mode: other apps running alongside the game, with Close actions that always ask first. */
export function AppsCard({ apps, game }: { apps: AppsView | null; game: string | null }) {
  const { ask, busy, failures, notice, dialog } = useAppCloser(game);
  const [showAll, setShowAll] = useState(false);

  const rows = apps?.rows ?? [];
  const safe = rows.filter((r) => r.bulkSafe && !busy.has(r.key));
  const visible = showAll ? rows : rows.slice(0, COLLAPSED_ROWS);

  const closedForGame = apps?.closedUntilGameEnds ?? [];

  return (
    <Card className="apps-card">
      <CardHead
        label="Background apps hurting your game"
        sub={
          apps?.gameRunning
            ? `${apps.total} apps running · biggest cost to your game first`
            : `No game running · what's using your PC now`
        }
        right={
          <button
            type="button"
            className="btn"
            disabled={safe.length === 0}
            onClick={() => ask({ kind: "bulk", rows: safe })}
            {...hint(EXPLAIN.closeAllSafe)}
          >
            Close all safe ({safe.length})
          </button>
        }
      />

      {(notice || closedForGame.length > 0) && (
        <div className="apps-notes" aria-live="polite">
          {notice && <span>{notice}</span>}
          {closedForGame.length > 0 && (
            <span>
              Closed until the game ends: {closedForGame.join(", ")} ·{" "}
              <button type="button" className="fix-link" onClick={() => reopenClosedApps().catch(reported)}>
                Reopen now
              </button>
            </span>
          )}
        </div>
      )}

      {rows.length === 0 ? (
        <div className="placeholder">Nothing else is using your PC noticeably right now.</div>
      ) : (
        <table className="apps">
          <thead>
            <tr>
              <th scope="col">App</th>
              <th scope="col" {...hint(EXPLAIN.impact)}>
                Impact
              </th>
              <th scope="col" className="num" {...hint(EXPLAIN.appCpu)}>
                CPU
              </th>
              <th scope="col" className="num" {...hint(EXPLAIN.appGpu)}>
                GPU
              </th>
              <th scope="col" className="num" {...hint(EXPLAIN.appRam)}>
                RAM
              </th>
              <th scope="col">
                <span className="sr-only">Action</span>
              </th>
            </tr>
          </thead>
          <tbody>
            {visible.map((r) => (
              <AppRowView
                key={r.key}
                row={r}
                busy={busy.has(r.key)}
                failure={failures[r.key] ?? null}
                onClose={() => ask({ kind: "one", row: r, untilGameEnds: r.action === "closeUntilGameEnds" })}
                onForce={() => ask({ kind: "force", row: r })}
              />
            ))}
          </tbody>
        </table>
      )}

      {rows.length > COLLAPSED_ROWS && (
        <button type="button" className="fix-link" onClick={() => setShowAll(!showAll)}>
          {showAll ? "Show fewer" : `Show all ${rows.length}`}
        </button>
      )}

      {dialog}
    </Card>
  );
}

function AppRowView({
  row: r,
  busy,
  failure,
  onClose,
  onForce,
}: {
  row: AppRow;
  busy: boolean;
  failure: Failure | null;
  onClose: () => void;
  onForce: () => void;
}) {
  const pill = IMPACT_PILL[r.impact];
  return (
    <>
      <tr className={failure ? "has-failure" : ""}>
        <td className="app-name">
          <span className="name" title={r.exe}>
            {r.name}
          </span>
          {r.processes > 1 && <span className="procs">{r.processes} processes</span>}
        </td>
        <td>
          <span className={`pill ${pill.cls}`} {...hint(r.reason)}>
            {pill.label}
          </span>
        </td>
        <td className="num">{cpuText(r.cpuPct)}%</td>
        <td className="num">{r.gpuPct == null ? gpuText(null) : `${gpuText(r.gpuPct)}%`}</td>
        <td className="num">{ramText(r.ramMb)}</td>
        <td className="action">
          {r.action === "protected" ? (
            <span className="protected" {...hint(r.protection ? PROTECTION_TEXT[r.protection] : "Protected.")}>
              Protected
            </span>
          ) : busy ? (
            <span className="closing">Closing…</span>
          ) : (
            <button type="button" className="btn small" onClick={onClose}>
              {r.action === "closeUntilGameEnds" ? "Close until game ends" : "Close"}
            </button>
          )}
        </td>
      </tr>
      {failure && (
        <tr className="failure">
          <td colSpan={6}>
            <span className="c-warn">{failure.message}</span>{" "}
            {failure.canForce && (
              <button type="button" className="fix-link" onClick={onForce}>
                Force close →
              </button>
            )}
          </td>
        </tr>
      )}
    </>
  );
}
