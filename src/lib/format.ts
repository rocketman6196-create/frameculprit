import type { TempUnit } from "../bindings/TempUnit";

export const DASH = "—";

/** Converts a Celsius reading to the user's unit. */
export function toUnit(celsius: number, unit: TempUnit): number {
  return unit === "f" ? (celsius * 9) / 5 + 32 : celsius;
}

export function unitSymbol(unit: TempUnit): string {
  return unit === "f" ? "°F" : "°C";
}

/** "64°" style short temperature, or a dash when missing. */
export function tempShort(celsius: number | null | undefined, unit: TempUnit): string {
  if (celsius == null || !Number.isFinite(celsius)) return DASH;
  return `${Math.round(toUnit(celsius, unit))}°`;
}

export function pct(value: number | null | undefined, decimals = 0): string {
  if (value == null || !Number.isFinite(value)) return DASH;
  return value.toFixed(decimals);
}

/** MHz to GHz with two decimals ("4.71"). */
export function ghz(mhz: number | null | undefined): string {
  if (mhz == null || !Number.isFinite(mhz) || mhz <= 0) return DASH;
  return (mhz / 1000).toFixed(2);
}

/** Megabytes to gigabytes; one decimal below 100 GB. */
export function gb(mb: number | null | undefined): string {
  if (mb == null || !Number.isFinite(mb)) return DASH;
  const g = mb / 1024;
  return g >= 100 ? g.toFixed(0) : g.toFixed(1);
}

/** Installed RAM is reported a little under the module size; round to the nearest whole GB. */
export function installedGb(mb: number): string {
  return `${Math.round(mb / 1024)} GB`;
}

export function watts(w: number | null | undefined): string {
  if (w == null || !Number.isFinite(w)) return DASH;
  return w.toFixed(0);
}

/** Position of a temperature on a bar that runs from `min` to `max`, clamped to 0..1. */
export function barFraction(value: number, min: number, max: number): number {
  if (!(max > min)) return 0;
  return Math.min(1, Math.max(0, (value - min) / (max - min)));
}

/** Temperature bar range: from 20 °C to a bit above the throttle point, so the red tick sits near the end. */
export function tempBarRange(throttleC: number): [number, number] {
  return [20, throttleC + 10];
}

/** "Intel(R) Core(TM) i5-14400" -> "Intel Core i5-14400". */
export function shortCpuName(name: string | null): string {
  if (!name) return "Unknown CPU";
  return name
    .replace(/\((R|TM)\)/gi, "")
    .replace(/\s+\d+-Core Processor$/i, "")
    .replace(/\s+CPU\s+@.*$/i, "")
    .replace(/\s+/g, " ")
    .trim();
}

/** "NVIDIA GeForce RTX 3060" -> "GeForce RTX 3060"; the product line already names the vendor. */
export function shortGpuName(name: string): string {
  return name.replace(/^(NVIDIA|AMD|Intel\(R\)|Intel)\s+/i, "").trim();
}

/** Elapsed session time: "4:07", or "1:02:33" past an hour. */
export function sessionClock(ms: number): string {
  const total = Math.max(0, Math.floor(ms / 1000));
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  const ss = String(s).padStart(2, "0");
  return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${ss}` : `${m}:${ss}`;
}

export function fps(value: number | null | undefined): string {
  if (value == null || !Number.isFinite(value)) return DASH;
  return value.toFixed(0);
}

/** The file name at the end of a path. */
export function fileName(path: string): string {
  return path.split(/[\\/]/).pop() ?? path;
}

/**
 * What a recording is getting: "60 FPS" when the file gets a new frame for every one of its `fps`, "60 of 144 FPS"
 * when the screen or the game gives fewer and the rest are repeats.
 */
export function recordingRate(captureFps: number, fps: number): string {
  const got = Math.round(captureFps);
  return got >= fps - 1 ? `${fps} FPS` : `${got} of ${fps} FPS`;
}
