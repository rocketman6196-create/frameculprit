import type { DriveView } from "../bindings/DriveView";
import type { Status } from "../bindings/Status";

/** "420 KB/s", "3.2 MB/s", "48 MB/s", "1.6 GB/s". */
export function rate(mbS: number | null | undefined): string {
  if (mbS == null || !Number.isFinite(mbS)) return "—";
  if (mbS < 0.001) return "0 MB/s";
  if (mbS < 1) return `${Math.round(mbS * 1024)} KB/s`;
  if (mbS < 10) return `${mbS.toFixed(1)} MB/s`;
  if (mbS < 1000) return `${Math.round(mbS)} MB/s`;
  return `${(mbS / 1024).toFixed(1)} GB/s`;
}

/** "512 GB", "1.8 TB". */
export function size(gb: number): string {
  return gb >= 1000 ? `${(gb / 1024).toFixed(1)} TB` : `${Math.round(gb)} GB`;
}

/** The worst temperature status across drives, for the card's pill. */
export function worst(drives: DriveView[]): Status | null {
  const order: Status[] = ["normal", "warm", "hot"];
  return drives.reduce<Status | null>((w, d) => {
    if (!d.tempStatus) return w;
    return w == null || order.indexOf(d.tempStatus) > order.indexOf(w) ? d.tempStatus : w;
  }, null);
}
