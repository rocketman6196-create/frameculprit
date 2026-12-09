import { useState, type ReactNode } from "react";
import type { AppRow } from "../bindings/AppRow";
import type { CloseMode } from "../bindings/CloseMode";
import type { CloseOutcome } from "../bindings/CloseOutcome";
import { closedSummary, confirmCopy, ramText, type Confirm } from "../lib/apps";
import { closeApps } from "../lib/backend";
import { ConfirmDialog } from "../ui/ConfirmDialog";
import { errorText } from "../lib/errors";

export type Failure = { message: string; canForce: boolean };

/** Asking to close apps, closing them after the user confirms, and what came of it. Shared by the background
 * apps table and the network panel, so every close goes through the same dialog. */
export function useAppCloser(game: string | null): {
  ask: (c: Confirm) => void;
  busy: Set<string>;
  failures: Record<string, Failure>;
  notice: string | null;
  dialog: ReactNode;
} {
  const [confirm, setConfirm] = useState<Confirm | null>(null);
  const [busy, setBusy] = useState<Set<string>>(new Set());
  const [failures, setFailures] = useState<Record<string, Failure>>({});
  const [notice, setNotice] = useState<string | null>(null);

  const run = async (targets: AppRow[], force: boolean) => {
    const keys = targets.map((r) => r.key);
    setBusy((b) => new Set([...b, ...keys]));
    setFailures((f) => Object.fromEntries(Object.entries(f).filter(([k]) => !keys.includes(k))));
    const byMode = (mode: CloseMode, list: AppRow[]) => (list.length ? closeApps(list.map((r) => r.key), mode) : Promise.resolve([]));
    let results: CloseOutcome[] = [];
    try {
      if (force) {
        results = await byMode("force", targets);
      } else {
        const sync = targets.filter((r) => r.action === "closeUntilGameEnds");
        const plain = targets.filter((r) => r.action !== "closeUntilGameEnds");
        results = (await Promise.all([byMode("untilGameEnds", sync), byMode("close", plain)])).flat();
      }
    } catch (e) {
      results = targets.map((r) => ({ key: r.key, name: r.name, ok: false, message: errorText(e), canForce: false }));
    }
    setBusy((b) => new Set([...b].filter((k) => !keys.includes(k))));
    const failed = results.filter((r) => !r.ok);
    setFailures((f) => ({
      ...f,
      ...Object.fromEntries(failed.map((r) => [r.key, { message: r.message ?? "It didn't close.", canForce: r.canForce }])),
    }));
    setNotice(closedSummary(results.filter((r) => r.ok).map((r) => r.name)));
  };

  const onConfirm = () => {
    if (!confirm) return;
    setConfirm(null);
    if (confirm.kind === "bulk") void run(confirm.rows, false);
    else void run([confirm.row], confirm.kind === "force");
  };

  const copy = confirm ? confirmCopy(confirm, game) : null;
  const dialog =
    confirm && copy ? (
      <ConfirmDialog title={copy.title} action={copy.action} danger={copy.danger} onConfirm={onConfirm} onCancel={() => setConfirm(null)}>
        <p>{copy.body}</p>
        {confirm.kind === "bulk" && (
          <ul className="dialog-list">
            {confirm.rows.map((r) => (
              <li key={r.key}>
                {r.name}
                <span>{r.action === "closeUntilGameEnds" ? "until the game ends" : ramText(r.ramMb)}</span>
              </li>
            ))}
          </ul>
        )}
      </ConfirmDialog>
    ) : null;

  return { ask: setConfirm, busy, failures, notice, dialog };
}
