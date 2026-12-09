import type { CheckStatus } from "../bindings/CheckStatus";
import type { SetupCheck } from "../bindings/SetupCheck";
import type { SetupReport } from "../bindings/SetupReport";

export const STATUS_LABEL: Record<CheckStatus, string> = { problem: "Fix", tip: "Tip", unknown: "Unknown", ok: "OK" };

/** The pill colour for each status. */
export const STATUS_PILL: Record<CheckStatus, string> = { problem: "hot", tip: "warm", unknown: "idle", ok: "normal" };

const GROUPS: { status: CheckStatus; heading: string }[] = [
  { status: "problem", heading: "Needs fixing" },
  { status: "tip", heading: "Worth trying" },
  { status: "unknown", heading: "Couldn't check" },
  { status: "ok", heading: "Looks good" },
];

/** Non-empty groups in display order. */
export function groupChecks(checks: SetupCheck[]): { status: CheckStatus; heading: string; checks: SetupCheck[] }[] {
  return GROUPS.map((g) => ({ ...g, checks: checks.filter((c) => c.status === g.status) })).filter((g) => g.checks.length > 0);
}

/** "2 to fix · 3 worth trying", or "Nothing to fix". */
export function setupSummary(report: Pick<SetupReport, "problems" | "tips">): string {
  const parts = [];
  if (report.problems > 0) parts.push(`${report.problems} to fix`);
  if (report.tips > 0) parts.push(`${report.tips} worth trying`);
  return parts.length ? parts.join(" · ") : "Nothing to fix";
}
