import type { UpdateStatus } from "../bindings/UpdateStatus";

/** One line for Settings → About. */
export function updateText(s: UpdateStatus, nowMs: number): string {
  switch (s.state) {
    case "idle":
      return "Not checked yet";
    case "checking":
      return "Checking…";
    case "downloading":
      return `Downloading ${s.version ?? "update"}${s.progressPct != null ? ` (${Math.round(s.progressPct)}%)` : ""}`;
    case "ready":
      return `${s.version ?? "An update"} is ready`;
    case "upToDate":
      return s.checkedMs != null ? `Up to date · checked ${ago(nowMs - s.checkedMs)}` : "Up to date";
    case "error":
      return s.message ?? "Couldn't check for updates";
  }
}

function ago(ms: number): string {
  const min = Math.floor(ms / 60_000);
  if (min < 1) return "just now";
  if (min < 60) return `${min} min ago`;
  const h = Math.floor(min / 60);
  return h < 24 ? `${h} h ago` : `${Math.floor(h / 24)} d ago`;
}
