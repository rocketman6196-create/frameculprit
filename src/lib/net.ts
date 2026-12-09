import type { AppRow } from "../bindings/AppRow";
import type { NetHog } from "../bindings/NetHog";
import type { Status } from "../bindings/Status";

export type PingPreset = { label: string; host: string; group: string };

/** Servers to ping. AWS's regional endpoints answer ping and sit in the same data-centre regions many game
 * servers use; the two DNS services answer from whichever site is nearest. */
export const PING_PRESETS: PingPreset[] = [
  { group: "Asia Pacific", label: "Singapore", host: "dynamodb.ap-southeast-1.amazonaws.com" },
  { group: "Asia Pacific", label: "Hong Kong", host: "dynamodb.ap-east-1.amazonaws.com" },
  { group: "Asia Pacific", label: "Tokyo", host: "dynamodb.ap-northeast-1.amazonaws.com" },
  { group: "Asia Pacific", label: "Seoul", host: "dynamodb.ap-northeast-2.amazonaws.com" },
  { group: "Asia Pacific", label: "Mumbai", host: "dynamodb.ap-south-1.amazonaws.com" },
  { group: "Asia Pacific", label: "Sydney", host: "dynamodb.ap-southeast-2.amazonaws.com" },
  { group: "Europe", label: "Frankfurt", host: "dynamodb.eu-central-1.amazonaws.com" },
  { group: "Europe", label: "Ireland", host: "dynamodb.eu-west-1.amazonaws.com" },
  { group: "Europe", label: "London", host: "dynamodb.eu-west-2.amazonaws.com" },
  { group: "Europe", label: "Stockholm", host: "dynamodb.eu-north-1.amazonaws.com" },
  { group: "Europe", label: "Milan", host: "dynamodb.eu-south-1.amazonaws.com" },
  { group: "Middle East and Africa", label: "UAE", host: "dynamodb.me-central-1.amazonaws.com" },
  { group: "Middle East and Africa", label: "Cape Town", host: "dynamodb.af-south-1.amazonaws.com" },
  { group: "Americas", label: "US East (Virginia)", host: "dynamodb.us-east-1.amazonaws.com" },
  { group: "Americas", label: "US East (Ohio)", host: "dynamodb.us-east-2.amazonaws.com" },
  { group: "Americas", label: "US West (Oregon)", host: "dynamodb.us-west-2.amazonaws.com" },
  { group: "Americas", label: "US West (California)", host: "dynamodb.us-west-1.amazonaws.com" },
  { group: "Americas", label: "Canada", host: "dynamodb.ca-central-1.amazonaws.com" },
  { group: "Americas", label: "São Paulo", host: "dynamodb.sa-east-1.amazonaws.com" },
  { group: "Nearest site", label: "Google DNS", host: "8.8.8.8" },
  { group: "Nearest site", label: "Cloudflare DNS", host: "1.1.1.1" },
];

export const QUALITY: Record<Status, { cls: string; label: string }> = {
  normal: { cls: "normal", label: "Good" },
  warm: { cls: "warm", label: "Fair" },
  hot: { cls: "hot", label: "Poor" },
};

/** "0.8", "12", "140". */
export function mbps(v: number | null | undefined): string {
  if (v == null || !Number.isFinite(v)) return "—";
  return v < 10 ? v.toFixed(1) : v.toFixed(0);
}

/** "OneDrive is uploading at 38 Mbps". */
export function hogText(h: NetHog): string {
  return `${h.name} is ${h.uploading ? "uploading" : "downloading"} at ${mbps(h.mbps)} Mbps`;
}

export type HogAction =
  | { kind: "close"; row: AppRow }
  | { kind: "advice"; text: string }
  | { kind: "none"; text: string | null };

/** What can be done about a bandwidth hog, using the same rules as the background apps table. */
export function hogAction(h: NetHog, rows: AppRow[], perApp: boolean): HogAction {
  if (!h.key) {
    return { kind: "none", text: perApp ? null : "Run as admin to see which app." };
  }
  const row = rows.find((r) => r.key === h.key);
  if (!row) return { kind: "none", text: null };
  if (row.action !== "protected") return { kind: "close", row };
  if (row.protection === "launcher") return { kind: "advice", text: `Pause the download in ${row.name}.` };
  return { kind: "none", text: "Protected." };
}
