import type { SessionReport } from "../bindings/SessionReport";
import { MARK_PATH } from "../ui/icons";
import { shortCpuName, shortGpuName } from "./format";
import { PALETTE } from "./palette";
import { duration, verdictSummary, when } from "./sessions";

/** 1200×630: the size Discord, Reddit and X show as a large preview. */
export const CARD_W = 1200;
export const CARD_H = 630;

/** The app icon (src-tauri/icons/app-icon.svg) with the mark in the user's accent, for a data URL. */
const iconSvg = (accent: string) =>
  `<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64" viewBox="0 0 32 32"><rect width="32" height="32" rx="7" fill="${PALETTE.bg}"/>` +
  `<rect x="0.5" y="0.5" width="31" height="31" rx="6.5" fill="none" stroke="${PALETTE.border}"/>` +
  `<path d="${MARK_PATH}" fill="none" stroke="${accent}" stroke-width="3" stroke-linecap="round" stroke-linejoin="round" ` +
  'transform="translate(3.2 3.2) scale(0.8)"/></svg>';

function loadIcon(accent: string): Promise<HTMLImageElement | null> {
  return new Promise((resolve) => {
    const img = new Image();
    img.onload = () => resolve(img);
    img.onerror = () => resolve(null);
    img.src = `data:image/svg+xml,${encodeURIComponent(iconSvg(accent))}`;
  });
}

/** The window's own colours (tokens.css); a canvas can't read CSS variables. tokens.test.ts keeps them equal. */
const C = PALETTE;

/** The numbers on the card, in display order. */
export function cardStats(r: SessionReport): { label: string; value: string }[] {
  const f = (v: number | null) => (v == null ? "—" : String(Math.round(v)));
  return [
    { label: "AVG FPS", value: f(r.avgFps) },
    { label: "1% LOW", value: f(r.low1Fps) },
    { label: "0.1% LOW", value: f(r.low01Fps) },
  ];
}

/** "Core i5-14400 · RTX 3060 · driver 32.0.15.6614". */
export function hardwareLine(r: SessionReport): string {
  const parts = [r.env.cpu ? shortCpuName(r.env.cpu) : null, r.env.gpu ? shortGpuName(r.env.gpu) : null];
  if (r.env.gpuDriver) parts.push(`driver ${r.env.gpuDriver}`);
  return parts.filter(Boolean).join(" · ");
}

/** Draws the share image for a report and returns it as PNG. */
export async function renderShareCard(r: SessionReport, accent: string): Promise<Blob> {
  await Promise.all(
    ["700 64px 'Chakra Petch'", "600 20px 'Chakra Petch'", "400 24px 'IBM Plex Sans'", "500 24px 'JetBrains Mono'"].map((f) =>
      document.fonts.load(f).catch(() => []),
    ),
  );
  const canvas = document.createElement("canvas");
  canvas.width = CARD_W;
  canvas.height = CARD_H;
  const g = canvas.getContext("2d");
  if (!g) throw new Error("Couldn't draw the image.");

  // Background with a soft accent glow, like the website.
  g.fillStyle = C.bg;
  g.fillRect(0, 0, CARD_W, CARD_H);
  const glow = g.createRadialGradient(CARD_W * 0.8, -80, 40, CARD_W * 0.8, -80, 700);
  glow.addColorStop(0, `${accent}33`);
  glow.addColorStop(1, `${accent}00`);
  g.fillStyle = glow;
  g.fillRect(0, 0, CARD_W, CARD_H);
  g.fillStyle = accent;
  g.fillRect(0, 0, CARD_W, 6);

  const pad = 64;
  // Brand.
  const icon = await loadIcon(accent);
  if (icon) g.drawImage(icon, pad, 50, 38, 38);
  g.fillStyle = C.text;
  g.font = "700 26px 'Chakra Petch', sans-serif";
  g.fillText("FrameCulprit", pad + 48, 78);
  g.textAlign = "right";
  g.fillStyle = C.muted;
  g.font = "400 20px 'IBM Plex Sans', sans-serif";
  g.fillText(when(r.startedMs), CARD_W - pad, 76);
  g.textAlign = "left";

  // Game and run.
  g.fillStyle = C.text;
  g.font = "700 60px 'Chakra Petch', sans-serif";
  g.fillText(fit(g, r.gameName, CARD_W - pad * 2), pad, 178);
  g.fillStyle = C["text-2"];
  g.font = "400 24px 'IBM Plex Sans', sans-serif";
  const sub = [r.kind === "benchmark" ? (r.label ?? "Benchmark") : `Session · ${duration(r.durationS)}`, verdictSummary(r.verdict, r.verdictShare)]
    .filter(Boolean)
    .join(" · ");
  g.fillText(fit(g, sub, CARD_W - pad * 2), pad, 222);

  // Three big numbers.
  const stats = cardStats(r);
  const gap = 24;
  const w = (CARD_W - pad * 2 - gap * 2) / 3;
  stats.forEach((s, i) => {
    const x = pad + i * (w + gap);
    const y = 262;
    g.fillStyle = C.surface;
    roundRect(g, x, y, w, 196, 18);
    g.fill();
    g.strokeStyle = C.border;
    g.lineWidth = 2;
    g.stroke();
    g.fillStyle = C.muted;
    g.font = "600 20px 'Chakra Petch', sans-serif";
    g.fillText(s.label, x + 28, y + 46);
    g.fillStyle = i === 0 ? accent : C.text;
    g.font = "700 96px 'Chakra Petch', sans-serif";
    g.fillText(s.value, x + 24, y + 156);
  });

  // Hardware and footer.
  g.fillStyle = C["text-2"];
  g.font = "400 22px 'IBM Plex Sans', sans-serif";
  g.fillText(fit(g, hardwareLine(r), CARD_W - pad * 2), pad, 520);
  g.fillStyle = C.muted;
  g.font = "400 18px 'IBM Plex Sans', sans-serif";
  g.fillText(`${r.stutters} stutter${r.stutters === 1 ? "" : "s"} · measured with FrameCulprit, free for Windows · never injects into games`, pad, 572);

  return new Promise((resolve, reject) => canvas.toBlob((b) => (b ? resolve(b) : reject(new Error("Couldn't make the image."))), "image/png"));
}

function roundRect(g: CanvasRenderingContext2D, x: number, y: number, w: number, h: number, r: number) {
  g.beginPath();
  g.roundRect(x, y, w, h, r);
}

/** Shortens text with an ellipsis until it fits. */
function fit(g: CanvasRenderingContext2D, text: string, max: number): string {
  if (g.measureText(text).width <= max) return text;
  let t = text;
  while (t.length > 1 && g.measureText(`${t}…`).width > max) t = t.slice(0, -1);
  return `${t}…`;
}

/** Puts the image on the clipboard, ready to paste into Discord or Reddit. */
export async function copyImage(blob: Blob): Promise<void> {
  await navigator.clipboard.write([new ClipboardItem({ "image/png": blob })]);
}
