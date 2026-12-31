// Fake telemetry for working on the UI in a plain browser (`pnpm dev`). Never loaded inside the app.
// Simulates a CS2 session at ~240 FPS with an occasional stutter.
import type { DlssMode } from "../bindings/DlssMode";
import type { DlssResult } from "../bindings/DlssResult";
import type { DlssStatus } from "../bindings/DlssStatus";
import type { AppRow } from "../bindings/AppRow";
import type { GameInsights } from "../bindings/GameInsights";
import type { Profile } from "../bindings/Profile";
import type { RecordingFile } from "../bindings/RecordingFile";
import type { SessionReport } from "../bindings/SessionReport";
import type { SessionReportView } from "../bindings/SessionReportView";
import type { SetupCheck } from "../bindings/SetupCheck";
import type { Settings } from "../bindings/Settings";
import type { SetupReport } from "../bindings/SetupReport";
import type { FrameBatch } from "../bindings/FrameBatch";
import type { Snapshot } from "../bindings/Snapshot";
import type { Timeline } from "../bindings/Timeline";
import type { StutterCause } from "../bindings/StutterCause";
import type { FanSet } from "../bindings/FanSet";
import type { TuningStatus } from "../bindings/TuningStatus";
import { curvePct } from "./tuning";

const CAUSES: StutterCause[] = [
  { kind: "diskIo", process: "steam.exe", detail: "Disk activity jumped to 96 MB/s (usually 2 MB/s). Busiest: steam.exe at 81 MB/s." },
  { kind: "backgroundApp", process: "OneDrive.exe", detail: "OneDrive.exe jumped from 0% to 64% of a CPU core." },
  {
    kind: "shaderCompile",
    process: null,
    detail: "The game's own CPU use jumped from 2.1 to 3.4 cores' worth with nothing else busy. That's the pattern of shader compilation, but it could also be loading or heavy game logic.",
  },
  { kind: "unknown", process: null, detail: "Nothing stood out in the half-second around this spike: no CPU, disk or network burst and no background app waking up." },
];

const sessionStart = Date.now() - 4 * 60_000 - 7_000;
let captureT = 0;
const recent: number[] = [];

export function startMockFrames(onBatch: (b: FrameBatch) => void): () => void {
  // Pre-fill the last minute so the graph isn't empty on load.
  emit(onBatch, 60_000);
  const id = window.setInterval(() => emit(onBatch, 250), 250);
  return () => window.clearInterval(id);
}

function emit(onBatch: (b: FrameBatch) => void, spanMs: number) {
  const frames: [number, number][] = [];
  const stutters: FrameBatch["stutters"] = [];
  const end = captureT + spanMs;
  while (captureT < end) {
    let ms = 4.1 + Math.random() * 0.5 + Math.sin(captureT / 4000) * 0.3;
    if (Math.random() < 0.0004) ms = 18 + Math.random() * 30;
    captureT += ms;
    frames.push([captureT, ms]);
    recent.push(ms);
    if (recent.length > 120) recent.shift();
    if (ms > 12) stutters.push({ tMs: captureT, ms, medianMs: 4.3, cause: CAUSES[Math.floor(Math.random() * CAUSES.length)] ?? null });
  }
  onBatch({ captureId: 1, frames, stutters });
}

const pings: (number | null)[] = [];
function pingHistory(): (number | null)[] {
  pings.push(Math.random() < 0.02 ? null : 13 + Math.random() * 4);
  if (pings.length > 60) pings.shift();
  return [...pings];
}

function mockApp(
  key: string,
  name: string,
  processes: number,
  cpuPct: number,
  gpuPct: number,
  ramMb: number,
  impact: AppRow["impact"],
  reason: string,
  action: AppRow["action"],
  protection: AppRow["protection"],
  bulkSafe: boolean,
): AppRow {
  return { key, name, exe: key, processes, cpuPct, gpuPct, ramMb, impact, reason, action, protection, bulkSafe };
}

export function startMock(onSnapshot: (s: Snapshot) => void): () => void {
  let t = 0;
  let cpuPeak = 0;
  let gpuPeak = 0;
  const tick = () => {
    t += 1;
    const wave = Math.sin(t / 6);
    const cpuTemp = 68 + wave * 6 + Math.random() * 2;
    const gpuTemp = 72 + wave * 4 + Math.random();
    cpuPeak = Math.max(cpuPeak, cpuTemp);
    gpuPeak = Math.max(gpuPeak, gpuTemp);
    const avg = 1000 / (recent.reduce((a, b) => a + b, 0) / Math.max(1, recent.length));
    onSnapshot({
      tMs: Date.now(),
      env: {
        isAdmin: asAdmin,
        pawnIoInstalled: true,
        pawnIoVersion: "2.2.0.0",
        driverDisabled: false,
        sensors: "running",
        sensorsMessage: null,
        frameCaptureAllowed: true,
        perfLogUsersPending: false,
      },
      game: noGame ? null : {
        name: "Counter-Strike 2",
        exe: "cs2.exe",
        pid: 4242,
        detectedAtMs: sessionStart,
        source: "known",
      },
      frames: {
        state: "capturing",
        message: null,
        avgFps: fgDemo ? avg * 2 : avg,
        renderedFps: fgDemo ? avg : null,
        generatedFps: fgDemo ? avg : null,
        hiddenFps: fgDemo ? 0 : null,
        frameTimeMs: 1000 / avg,
        low1Fps: 198,
        low01Fps: 104,
        low01Warn: true,
        capFps: null,
        presentMode: "independentFlip",
        stutters: 3,
        recentStutters: 1,
        stutterCauses: [
          { kind: "diskIo", process: "steam.exe", count: 2 },
          { kind: "unknown", process: null, count: 1 },
        ],
        gpuBusyPct: 96,
        cpuBusyPct: 58,
      },
      cpu: {
        name: "Intel(R) Core(TM) i5-14400",
        tempC: { value: cpuTemp, missing: null },
        tempPeakC: cpuPeak,
        tempStatus: cpuTemp > 85 ? "warm" : "normal",
        throttleC: 100,
        throttleMeasured: true,
        loadPct: 34 + wave * 10,
        maxCoreLoadPct: 88 + wave * 8,
        clockMhz: 4400 + wave * 200,
        powerW: { value: 62 + wave * 10, missing: null },
      },
      gpu: {
        name: "NVIDIA GeForce RTX 3060",
        vendor: "nvidia",
        idleCard: null,
        tempC: { value: gpuTemp, missing: null },
        tempPeakC: gpuPeak,
        tempStatus: gpuTemp >= 75 ? "warm" : "normal",
        throttleC: 83,
        loadPct: { value: 97, missing: null },
        hotspotC: { value: gpuTemp + 13, missing: null },
        hotspotStatus: gpuTemp + 13 >= 90 ? "warm" : "normal",
        vramUsedMb: 8200,
        vramTotalMb: 12288,
        clockMhz: 1882,
        powerW: 165,
      },
      ram: {
        totalMb: 32613,
        usedMb: 14200,
        usedPct: 43.5,
        freeMb: 18413,
        gameMb: 6100,
        appsMb: 4300,
        windowsMb: 3800,
        kind: "DDR5",
        speedMts: 6000,
        modules: 2,
        channelMode: "Dual-channel",
        channelModeInferred: true,
        pagingMbS: 0,
        pagingActive: false,
        topApp: { name: "chrome.exe", mb: 1830, processes: 14 },
      },
      footprint: { cpuPct: 0.4, ramMb: 118, processes: 7 },
      drives: [
        { number: 2, name: "ADATA LEGEND 860", kind: "NVMe SSD", letters: ["C:"], tempC: 44 + wave, tempStatus: "normal", hotC: 70, readMbS: 12.4 + wave * 5, writeMbS: 0.8, activePct: 6 + wave * 4, usedGb: 1004, totalGb: 1862 },
        { number: 3, name: "ADATA LEGEND 860", kind: "NVMe SSD", letters: ["D:"], tempC: 31, tempStatus: "normal", hotC: 70, readMbS: 0, writeMbS: 1.75, activePct: 0.7, usedGb: 84, totalGb: 531 },
        { number: 1, name: "TOSHIBA MQ04ABF100", kind: "SATA hard drive", letters: ["F:"], tempC: 47, tempStatus: "warm", hotC: 55, readMbS: 38, writeMbS: 0, activePct: 71, usedGb: 630, totalGb: 931 },
        { number: 0, name: "WDC WD5000LPVX-00V0TT0", kind: "SATA hard drive", letters: ["E:"], tempC: null, tempStatus: null, hotC: 55, readMbS: 0, writeMbS: 0, activePct: 0, usedGb: 324, totalGb: 466 },
      ],
      clips: {
        replayActive: clipDemo,
        replayReadyS: clipDemo ? 30 : 0,
        recording: recDemo,
        recordingS: recDemo ? (Date.now() / 1000) % 90 : 0,
        fps: 60,
        captureFps: recDemo || clipDemo ? 59.9 : null,
        screenHz: 144,
        lastSaved: clipDemo ? String.raw`C:\Users\you\Videos\FrameCulprit\Counter-Strike 2 2026-10-18T12-41-09Z replay.mp4` : null,
        lastSavedMs: clipDemo ? Date.now() - 2000 : null,
        message: null,
        saveHotkey: "Alt+Shift+S",
        recordHotkey: "Alt+Shift+R",
        hotkeyMessage: null,
      },
      tuning: mockTuningStatus(cpuTemp, gpuTemp),
      dlss: mockDlss.status(),
      alerts: alertDemo
        ? [{ kind: "gpuHot", title: "GPU at 84 °C", body: "It's at its temperature limit, so clocks and FPS may drop. Check fans and airflow.", tMs: Date.now() }]
        : [],
      update: { state: "ready", current: "1.0.0", version: "1.0.1", notes: "Fixes and small improvements.", progressPct: null, message: null, checkedMs: Date.now() },
      overlay: { visible: false, blockedByExclusive: false, hotkey: "Alt+F", hotkeyMessage: null, preset: "standard", widgetInstalled: false },
      session: {
        profile: "Counter-Strike 2",
        actions: ["Closed Spotify.exe", "Closed OneDrive.exe until the game ends", "Power plan: High performance"],
        capReminder: null,
        lastReport: mockSessions.find((s) => s.kind === "session") ?? null,
      },
      net: {
        ping: {
          state: "running",
          message: null,
          pingMs: 14 + Math.random() * 2,
          jitterMs: 1.4,
          lossPct: 0,
          status: "normal",
          recentMs: pingHistory(),
        },
        downMbps: 3.2 + wave,
        upMbps: 41.5 + wave * 3,
        perApp: true,
        perAppMessage: null,
        top: [
          { key: "onedrive.exe", name: "Microsoft OneDrive", downMbps: 0.1, upMbps: 40.2 + wave * 3 },
          { key: "chrome.exe", name: "Google Chrome", downMbps: 2.4, upMbps: 0.3 },
          { key: "discord.exe", name: "Discord", downMbps: 0.2, upMbps: 0.1 },
        ],
        hogs: [{ key: "onedrive.exe", name: "Microsoft OneDrive", uploading: true, mbps: 40.2 + wave * 3 }],
        gameMbps: 0.4,
      },
      apps: {
        total: 41,
        gameRunning: true,
        closedUntilGameEnds: [],
        rows: [
          mockApp("chrome.exe", "Google Chrome", 23, 4.8 + wave, 6, 2140, "high", "Using 6% of the GPU while the game needs all of it.", "close", null, true),
          mockApp("onedrive.exe", "Microsoft OneDrive", 1, 3.1, 0, 180, "medium", "Using 3.1% of your CPU.", "closeUntilGameEnds", null, true),
          mockApp("discord.exe", "Discord", 6, 1.2, 2, 610, "medium", "Holding 0.6 GB of RAM.", "protected", "chat", false),
          mockApp("spotify.exe", "Spotify", 5, 0.6, 1, 420, "low", "Barely using the PC right now.", "close", null, false),
          mockApp("code.exe", "Visual Studio Code", 14, 0.9, 0, 980, "medium", "Holding 1.0 GB of RAM.", "close", null, false),
          mockApp("steam.exe", "Steam", 1, 0.3, 0, 160, "low", "Barely using the PC right now.", "protected", "launcher", false),
          mockApp("steamwebhelper.exe", "Steam Client WebHelper", 7, 0.4, 1, 390, "low", "Barely using the PC right now.", "protected", "launcher", false),
          mockApp("nvidia broadcast.exe", "NVIDIA Broadcast", 1, 1.8, 4, 310, "medium", "Using 4% of the GPU.", "protected", "audio", false),
          mockApp("msedge.exe", "Microsoft Edge", 9, 0.2, 0, 350, "low", "Barely using the PC right now.", "close", null, false),
        ],
      },
      verdict: t < 5
        ? {
            state: "collecting",
            kind: null,
            headline: "Analysing…",
            status: "normal",
            confidence: null,
            explanation: "Watching the game for 5 seconds before giving a verdict.",
            suggestion: null,
            evidence: [],
            also: [],
            seconds: t,
            windowSeconds: 10,
          }
        : {
            state: "ready",
            kind: "gpuBound",
            headline: "GPU-bound · healthy",
            status: "normal",
            confidence: "high",
            explanation:
              "Your GPU is working at 97% while the CPU averages 34%, so the graphics card is setting your frame rate. That's the healthy kind of limit: you're getting what the GPU can deliver.",
            suggestion:
              "For more FPS, lower the resolution scale (or turn on DLSS or FSR) or shadow quality. Those cost the GPU the most.",
            evidence: [
              { label: "GPU load", value: "97%", rule: "≥ 95%", met: true },
              { label: "CPU load", value: "34%", rule: "< 80%", met: true },
              { label: "GPU busy per frame", value: "96%", rule: "≥ 90% (PresentMon)", met: true },
              { label: "Throttling", value: "None", rule: "none", met: true },
              { label: "Held for", value: "10 of the last 10 s", rule: "at least 60% of the window", met: true },
            ],
            also: ["3 stutters in the last 60 s: 2 disk I/O (steam.exe), 1 unknown."],
            seconds: 10,
            windowSeconds: 10,
          },
    });
  };
  tick();
  const id = window.setInterval(tick, 1000);
  return () => window.clearInterval(id);
}

// ---------- Session history and profiles (browser only) ----------

function mockSession(id: number, daysAgo: number, minutes: number, avg: number, low1: number, stutters: number, gpuPeak: number): SessionReport {
  const ended = Date.now() - daysAgo * 86_400_000 - 3_600_000;
  return {
    id,
    gameExe: "cs2.exe",
    gameName: "Counter-Strike 2",
    startedMs: ended - minutes * 60_000,
    endedMs: ended,
    durationS: minutes * 60,
    frames: Math.round(avg * minutes * 60),
    avgFps: avg,
    renderedFps: null,
    low1Fps: low1,
    low01Fps: low1 * 0.6,
    stutters,
    causes: stutters ? [{ kind: "diskIo", process: "steam.exe", count: Math.ceil(stutters / 2) }, { kind: "unknown", process: null, count: Math.floor(stutters / 2) }] : [],
    ordinaryChecks: minutes * 28,
    ordinary: [],
    cpuPeakC: 78,
    gpuPeakC: gpuPeak,
    ramPeakMb: 15_800,
    ramPeakPct: 48,
    gameRamPeakMb: 6_300,
    verdict: "gpuBound",
    verdictShare: 0.82,
    profile: "Counter-Strike 2",
    kind: "session",
    label: null,
    env: {
      cpu: "Intel(R) Core(TM) i5-14400",
      gpu: "NVIDIA GeForce RTX 3060",
      gpuDriver: daysAgo > 0 ? "32.0.15.6094" : "32.0.15.6614",
      windows: "Windows 11 24H2 (build 26100.2314)",
      gameVersion: "1.40.2.7",
    },
    framePcts: mockPcts(1000 / avg, 1000 / (low1 * 0.6)),
    files: [],
  };
}

/** A plausible frame-time percentile curve from the median to the 0.1% low. */
function mockPcts(medianMs: number, worstMs: number): number[] {
  const p = [0.01, 0.05, 0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9, 0.95, 0.97, 0.99, 0.995, 0.999];
  return p.map((x) => medianMs * (0.85 + 0.3 * x) + (worstMs - medianMs * 1.15) * Math.pow(x, 40));
}

/** `pnpm dev` with `?nogame` shows the dashboard between games (session report, update banner); `?admin` shows
 * it with full sensor access (no admin banner), as in the website's screenshots. */
const noGame = new URLSearchParams(window.location.search).has("nogame");
/** `?shot` is the website's hero screenshot: full sensor access, so no banner about admin rights. */
const shot = new URLSearchParams(window.location.search).has("shot");
const asAdmin = shot || new URLSearchParams(window.location.search).has("admin");
/** `?alert` shows an alert in the overlay. */
const alertDemo = new URLSearchParams(window.location.search).has("alert");
/** `?clip` shows instant replay on and a clip just saved; `?rec` a recording in progress. */
const clipDemo = new URLSearchParams(window.location.search).has("clip");
const recDemo = new URLSearchParams(window.location.search).has("rec");
/** `?fg` shows generated frames told apart, and a DLSS comparison measured in full. */
const fgDemo = new URLSearchParams(window.location.search).has("fg");

/** The DLSS comparison, with results that appear after a shortened measurement. */
function mockDlssResult(mode: DlssMode): DlssResult {
  const fpsFor = { off: 41, on: 67, frameGen: 112 }[mode];
  const rendered = mode === "frameGen" ? 58 : null;
  return { mode, measuredMs: Date.now() - 600_000, seconds: 30, fps: fpsFor, renderedFps: rendered, low1Fps: (rendered ?? fpsFor) * 0.74, doubt: null };
}

const dlssState = {
  results: fgDemo ? (["off", "on", "frameGen"] as const).map(mockDlssResult) : shot ? [] : [mockDlssResult("off")],
  run: null as { mode: DlssMode; startMs: number } | null,
};

export const mockDlss = {
  measure(mode: DlssMode) {
    dlssState.run = { mode, startMs: Date.now() };
  },
  cancel() {
    dlssState.run = null;
  },
  clear() {
    dlssState.results = [];
  },
  status(): DlssStatus {
    const run = dlssState.run;
    const gone = run ? (Date.now() - run.startMs) / 1000 : 0;
    if (run && gone > 15) {
      dlssState.results = [...dlssState.results.filter((r) => r.mode !== run.mode), { ...mockDlssResult(run.mode), measuredMs: Date.now() }];
      dlssState.run = null;
    }
    return {
      gameExe: noGame ? null : "cs2.exe",
      gameName: noGame ? null : "Counter-Strike 2",
      results: noGame ? [] : dlssState.results,
      measuring: dlssState.run ? { mode: dlssState.run.mode, countdown: gone < 5, leftS: gone < 5 ? 5 - gone : 35 - gone } : null,
      message: null,
    };
  },
};

export const mockSessions: SessionReport[] = [
  mockSession(5, 0, 38, 244, 188, 4, 75),
  // A benchmark run saved before 1.2.0 removed benchmarks: such runs still list and open.
  {
    ...mockSession(4, 1, 1, 236, 170, 2, 79),
    kind: "benchmark",
    label: "Benchmark · 60 s",
    durationS: 60,
    files: [String.raw`C:\Users\you\Documents\FrameCulprit\Benchmarks\Counter-Strike 2 frames.csv`, String.raw`C:\Users\you\Documents\FrameCulprit\Benchmarks\Counter-Strike 2 sensors.csv`],
  },
  mockSession(3, 0, 42, 238, 181, 6, 76),
  { ...mockSession(2, 1, 95, 211, 176, 14, 80), gameExe: "cs2.exe" },
  { ...mockSession(1, 4, 63, 142, 104, 3, 81), id: 1, gameExe: "r5apex.exe", gameName: "Apex Legends", verdict: "cpuBound", verdictShare: 0.64 },
];

/** Counter-Strike has ten sessions with a driver update among them; Apex too few to say anything. */
export function mockInsights(gameExe: string): GameInsights {
  const none = { shifts: [], culprits: [], loading: null, usuallyBusy: [] };
  if (gameExe !== "cs2.exe") return { ...none, checkedSessions: 1, trend: [{ id: 1, startedMs: Date.now() - 4 * 86_400_000, fps: 142, low1Fps: 104, changes: [] }] };
  const low = [201, 196, 204, 199, 207, 176, 170, 181, 176, 173];
  return {
    checkedSessions: 10,
    trend: low.map((low1Fps, i) => ({
      id: [2, 3, 5][i % 3]!,
      startedMs: Date.now() - (10 - i) * 86_400_000 * 1.3,
      fps: 240 + ((i * 37) % 11) - 5,
      low1Fps,
      changes: i === 5 ? ["Graphics driver: 32.0.15.6094 → 32.0.15.6614"] : i === 8 ? ["Game version: 1.40.2.6 → 1.40.2.7"] : [],
    })),
    shifts: [{ id: 3, what: ["Graphics driver"], metric: "1% low", before: 201, after: 176, sessionsBefore: 5, sessionsAfter: 3 }],
    culprits: [
      { name: "msedge.exe", stutters: 18, sessions: 4, byChance: 2.6, blocked: null },
      { name: "chrome.exe", stutters: 9, sessions: 3, byChance: 1.1, blocked: null },
      { name: "nvcontainer.exe", stutters: 7, sessions: 3, byChance: 0.3, blocked: "windows" },
      { name: "Discord.exe", stutters: 5, sessions: 2, byChance: 0.8, blocked: "protected" },
    ],
    loading: { name: "Counter-Strike 2", stutters: 12, sessions: 5, byChance: 2, blocked: null },
    usuallyBusy: ["Code.exe", "steamwebhelper.exe"],
  };
}

/** A session over time: warm-up, a loading screen, a rough patch, and stutters. The oldest sessions have none. */
export function mockTimeline(id: number): Timeline | null {
  const r = mockSessions.find((s) => s.id === id);
  if (!r || id <= 1) return null;
  const stepS = Math.max(1, Math.ceil(r.durationS / 1200));
  const n = Math.floor(r.durationS / stepS);
  const wave = (i: number, k: number) => Math.sin(i / k) + Math.sin(i / (k * 2.7) + 1);
  const at = (f: (i: number, p: number) => number | null) => Array.from({ length: n }, (_, i) => f(i, i / n));
  const loading = (p: number) => p > 0.42 && p < 0.44;
  const rough = (p: number) => p > 0.7 && p < 0.8;
  const avg = r.avgFps ?? 200;
  const kinds = ["diskIo", "gpuFrame", "unknown", "backgroundApp"] as const;
  const stutters = Array.from({ length: r.stutters }, (_, i) => ({
    atS: r.durationS * (i % 2 ? 0.7 + (0.1 * i) / r.stutters : (i + 0.5) / r.stutters),
    ms: 24 + ((i * 37) % 70),
    kind: kinds[i % 4]!,
    process: i % 4 === 0 ? "steam.exe" : i % 4 === 3 ? "OneDrive.exe" : null,
  })).sort((a, b) => a.atS - b.atS);
  const worst = new Map<number, number>();
  for (const s of stutters) worst.set(Math.floor(s.atS / stepS), Math.max(s.ms, worst.get(Math.floor(s.atS / stepS)) ?? 0));
  return {
    stepS,
    fps: at((i, p) => (loading(p) ? null : Math.round((avg + wave(i, 9) * 12) * (rough(p) ? 0.7 : 1)))),
    worstMs: at((i, p) => (loading(p) ? null : (worst.get(i) ?? (1000 / avg) * (rough(p) ? 1.8 : 1.25 + 0.2 * wave(i, 3))))),
    cpuC: at((i, p) => Math.round(52 + 24 * Math.min(1, p * 8) + wave(i, 15))),
    gpuC: at((i, p) => Math.round(45 + 29 * Math.min(1, p * 5) + wave(i, 21))),
    cpuPct: at((i, p) => Math.round(loading(p) ? 70 : 41 + wave(i, 5) * 5)),
    gpuPct: at((i, p) => Math.round(loading(p) ? 12 : 94 + wave(i, 7) * 2)),
    vramMb: at((_, p) => Math.round(5200 + 1600 * Math.min(1, p * 3))),
    ramMb: at((_, p) => Math.round(14_000 + 1800 * p)),
    stutters,
  };
}

export function mockReportView(id: number, compareWith: number | null = null): SessionReportView | null {
  const report = mockSessions.find((s) => s.id === id);
  if (!report) return null;
  const previous =
    (compareWith != null
      ? mockSessions.find((s) => s.id === compareWith)
      : mockSessions.find((s) => s.gameExe === report.gameExe && s.kind === report.kind && s.startedMs < report.startedMs)) ?? null;
  return {
    report,
    previous,
    changes:
      previous && previous.env.gpuDriver !== report.env.gpuDriver
        ? [`Graphics driver: ${previous.env.gpuDriver} \u2192 ${report.env.gpuDriver}`]
        : [],
    causesText: report.causes.map((c) => `${c.count} ${c.kind === "diskIo" ? "disk I/O" : c.kind}${c.process ? ` (${c.process})` : ""}`).join(", "),
    comparison: previous
      ? [
          { label: "Average FPS", current: "238", previous: "211", change: "+13%", better: true },
          { label: "1% low", current: "181", previous: "176", change: "+3%", better: true },
          { label: "0.1% low", current: "109", previous: "106", change: "+3%", better: null },
          { label: "Stutters per hour", current: "9", previous: "9", change: "−3%", better: null },
          { label: "CPU peak", current: "78 °C", previous: "78 °C", change: "+0 °C", better: null },
          { label: "GPU peak", current: "76 °C", previous: "80 °C", change: "−4 °C", better: true },
        ]
      : [],
  };
}

export const mockProfiles: Profile[] = [
  {
    gameExe: "cs2.exe",
    fanSet: null,
    closeApps: ["Spotify.exe"],
    closeUntilEnd: ["OneDrive.exe"],
    lowerPriority: ["chrome.exe"],
    powerPlan: "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c",
    overlayPreset: "esportsMinimal",
    driverCap: true,
    fpsCap: 237,
  },
];

const mockChecks: SetupCheck[] = [
  {
    id: "refresh:0",
    area: "Display",
    status: "problem",
    title: "DELL S2721DGF runs at 60 Hz instead of 165 Hz",
    detail:
      "It supports 165 Hz at 2560 × 1440. At 60 Hz you see at most 60 frames a second, however fast the game runs, and motion looks less smooth.",
    fix: "Settings → System → Display → Advanced display → Choose a refresh rate: 165 Hz. If it doesn't stick, check the cable: DisplayPort, or HDMI 2.0 or newer, carries high refresh rates.",
    page: "display",
  },
  {
    id: "driver:0",
    area: "Graphics",
    status: "tip",
    title: "RTX 3060 driver is 14 months old",
    detail: "Version 580.88. New drivers often fix performance and stutter in recent games.",
    fix: "Get the latest driver from the NVIDIA app or nvidia.com/drivers.",
    page: null,
  },
  {
    id: "mouse",
    area: "Windows",
    status: "tip",
    title: "Mouse acceleration is on",
    detail:
      "\"Enhance pointer precision\" moves the pointer further when you move the mouse faster. Most shooters read the mouse directly and ignore it, but in games that don't, the same flick doesn't always turn the same amount.",
    fix: "Settings → Bluetooth & devices → Mouse → Additional mouse settings → Pointer Options → Enhance pointer precision: off.",
    page: "mouse",
  },
  { id: "pcie:0", area: "Graphics", status: "ok", title: "RTX 3060: PCIe x16", detail: "Its full width (x16).", fix: null, page: null },
  { id: "ram-speed", area: "Memory", status: "ok", title: "RAM runs at its rated 6000 MT/s", detail: "Your DDR5 runs as fast as its part number says it can.", fix: null, page: null },
  { id: "ram-channels", area: "Memory", status: "ok", title: "Dual-channel (2 modules)", detail: "The processor gets the full memory bandwidth.", fix: null, page: null },
  { id: "power", area: "Windows", status: "ok", title: "Power plan: Balanced", detail: "Balanced is fine for games on current processors; High performance gains little.", fix: null, page: null },
  { id: "game-mode", area: "Windows", status: "ok", title: "Game Mode is on", detail: "Windows Update waits while you play.", fix: null, page: null },
  { id: "space", area: "Storage", status: "ok", title: "C: has 853 GB free", detail: "Plenty for the page file, updates and shader caches.", fix: null, page: null },
];

export function mockSetupReport(): SetupReport {
  return { checks: mockChecks, problems: 1, tips: 2, ranAtMs: Date.now() };
}

// ---------- Tuning ----------
// A stateful stand-in for the backend, so the Tuning drawer can be clicked through in a browser: Apply starts the
// 15 s countdown, Keep saves, and the fans follow their curves. `?admin` makes it writable.

const STOCK_GPU = { powerLimitW: null, coreOffsetMhz: 0, memOffsetMhz: 0 };
type MockApplied = { gpu: TuningStatus["appliedGpu"]; fansOn: boolean; trialSet: FanSet | null };
const mockTuningState = {
  enabled: new URLSearchParams(window.location.search).has("tuning"),
  applyAtStart: false,
  proven: false,
  fanSets: [{ name: "My fans", fans: [] }] as FanSet[],
  defaultSet: "My fans",
  applied: { gpu: { ...STOCK_GPU }, fansOn: false, trialSet: null } as MockApplied,
  previous: null as MockApplied | null,
  deadline: 0,
  pct: {} as Record<string, number>,
};

const MOCK_FANS: TuningStatus["fans"] = [
  { id: "nvml/0", name: "NVIDIA GeForce RTX 3060 fans", group: "gpu", rpm: 0, pct: 0, minPct: 30, maxPct: 100, controlled: false },
  { id: "/lpc/nct6798d/0/control/0", name: "CPU Fan", group: "motherboard", rpm: 0, pct: 0, minPct: 0, maxPct: 100, controlled: false },
  { id: "/lpc/nct6798d/0/control/1", name: "System Fan #1", group: "motherboard", rpm: 0, pct: 0, minPct: 0, maxPct: 100, controlled: false },
];

function mockTuningStatus(cpuC: number, gpuC: number): TuningStatus {
  const m = mockTuningState;
  if (m.previous && Date.now() >= m.deadline) {
    m.applied = m.previous;
    m.previous = null;
  }
  const set = m.applied.fansOn ? (m.applied.trialSet ?? m.fanSets.find((s) => s.name === m.defaultSet) ?? null) : null;
  const temps = { cpu: cpuC, gpu: gpuC, gpuHotspot: gpuC + 11, hottest: Math.max(cpuC, gpuC) };
  const fans = MOCK_FANS.map((f) => {
    const s = set?.fans.find((x) => x.fanId === f.id);
    const t = s ? temps[s.source] : 0;
    const want = !s || s.mode === "auto" ? null : t >= s.criticalC ? 100 : s.mode === "fixed" ? s.fixedPct : Math.max(s.minPct, curvePct(s.points, t));
    const auto = f.group === "gpu" ? Math.max(0, (gpuC - 50) * 2.2) : 30 + (cpuC - 40) * 0.8;
    const pct = Math.round(want ?? auto);
    return { ...f, pct, rpm: pct === 0 ? 0 : Math.round(pct * (f.group === "gpu" ? 33 : 18)), controlled: want != null };
  });
  return {
    state: !m.enabled ? "off" : asAdmin ? "ready" : "needsAdmin",
    message: null,
    notice: null,
    error: null,
    enabled: m.enabled,
    applyAtStart: m.applyAtStart,
    proven: m.proven,
    fanSets: m.fanSets,
    defaultSet: m.defaultSet,
    gpu: {
      name: "NVIDIA GeForce RTX 3060",
      caps: { powerMinW: 100, powerMaxW: 170, powerDefaultW: 170, offsets: true, coreMinMhz: -1000, coreMaxMhz: 1000, memMinMhz: -2000, memMaxMhz: 6000 },
      powerLimitW: m.applied.gpu.powerLimitW ?? 170,
      coreOffsetMhz: m.applied.gpu.coreOffsetMhz,
      memOffsetMhz: m.applied.gpu.memOffsetMhz,
    },
    vendorNote: null,
    fans,
    appliedGpu: m.applied.gpu,
    fansOn: m.applied.fansOn,
    fanSet: m.applied.trialSet?.name ?? m.defaultSet,
    fanSetFromProfile: false,
    trialSet: m.applied.trialSet,
    cpuC,
    gpuC,
    gpuHotspotC: gpuC + 11,
    keepS: m.previous ? Math.max(0, Math.ceil((m.deadline - Date.now()) / 1000)) : null,
    custom: m.applied.fansOn || m.applied.gpu.powerLimitW != null || m.applied.gpu.coreOffsetMhz !== 0 || m.applied.gpu.memOffsetMhz !== 0,
  };
}

export const mockTuning = {
  apply(gpu: TuningStatus["appliedGpu"], fansOn: boolean, set: FanSet) {
    const m = mockTuningState;
    if (!asAdmin) throw new Error("Tuning needs FrameCulprit running as administrator.");
    m.previous = m.previous ?? m.applied;
    m.applied = { gpu, fansOn, trialSet: set };
    m.deadline = Date.now() + 15_000;
  },
  keep() {
    const m = mockTuningState;
    if (!m.previous) throw new Error("Too late: the change was already undone.");
    m.previous = null;
    const set = m.applied.trialSet;
    if (set) {
      m.fanSets = [...m.fanSets.filter((s) => s.name !== set.name), set];
      m.defaultSet = set.name;
    }
    m.applied = { ...m.applied, trialSet: null };
    m.proven = false;
  },
  revert() {
    const m = mockTuningState;
    if (m.previous) m.applied = m.previous;
    m.previous = null;
  },
  reset() {
    const m = mockTuningState;
    m.applied = { gpu: { ...STOCK_GPU }, fansOn: false, trialSet: null };
    m.previous = null;
  },
  options(enabled: boolean, applyAtStart: boolean) {
    mockTuningState.enabled = enabled;
    mockTuningState.applyAtStart = applyAtStart;
  },
  deleteSet(name: string) {
    const m = mockTuningState;
    if (m.fanSets.length > 1) m.fanSets = m.fanSets.filter((s) => s.name !== name);
    if (m.defaultSet === name) m.defaultSet = m.fanSets[0]?.name ?? m.defaultSet;
  },
};

// ---------- Browser preview (`pnpm dev` without Tauri) ----------

/** Settings for the browser preview. The app itself never falls back to these: it waits for the real ones. */
export const mockSettings: Settings = {
  tempUnit: "c",
  accent: "#C8F031",
  disableDriver: false,
  customGames: [],
  perfLogUsersRequested: false,
  // The real default list comes from the backend with the rest of the settings.
  protectedApps: ["Discord.exe"],
  pingHost: null,
  pingLabel: null,
  overlay: { enabled: true, corner: "topLeft", preset: "standard", hotkey: "Alt+F" },
  startWithWindows: false,
  checkUpdates: true,
  logSessionsCsv: false,
  alerts: {
    enabled: true,
    notify: false,
    throttling: true,
    vram: true,
    ram: true,
    temps: true,
    ping: true,
    cpuMaxC: null,
    gpuMaxC: null,
    pingMaxMs: 120,
  },
  clips: {
    replay: false,
    replayS: 30,
    saveHotkey: "Alt+Shift+S",
    recordHotkey: "Alt+Shift+R",
    quality: "medium",
    fps: 60,
    audio: true,
    folder: null,
  },
  tuning: {
    enabled: false,
    applyAtStart: false,
    proven: false,
    gpu: { powerLimitW: null, coreOffsetMhz: 0, memOffsetMhz: 0 },
    gpuName: null,
    fansOn: false,
    fanSets: [{ name: "My fans", fans: [] }],
    fanSet: "My fans",
  },
};

/** `?fail=boot` or `?fail=save` in the preview's address makes that step fail, to see the error screens. */
function failing(what: string): boolean {
  return new URLSearchParams(location.search).getAll("fail").includes(what);
}

let bootAttempts = 0;

/** Settings for the preview. With `?fail=boot` the first try fails and Retry works. */
export async function mockLoadSettings(): Promise<Settings> {
  await new Promise((r) => setTimeout(r, 250));
  bootAttempts += 1;
  if (failing("boot") && bootAttempts === 1) throw "The settings file couldn't be read (browser preview).";
  return mockSettings;
}

export async function mockSaveSettings(settings: Settings): Promise<Settings> {
  await new Promise((r) => setTimeout(r, 150));
  if (failing("save")) throw "The settings file couldn't be written (browser preview).";
  return settings;
}

/** With `?notice` the preview shows a start-up notice. */
export function mockNotices(): string[] {
  return new URLSearchParams(location.search).has("notice")
    ? ["One setting couldn't be read and went back to its default: overlay.corner. The original file was kept as settings.json.bad."]
    : [];
}

// ---------- Recordings ----------

const HOUR = 3_600_000;
let mockRecordingList: RecordingFile[] = [
  { name: "Counter-Strike 2 2026-12-09T20-14-03Z replay.mp4", game: "Counter-Strike 2", kind: "replay", savedMs: Date.now() - 2 * HOUR, durationS: 30.4, bytes: 61_000_000 },
  { name: "Counter-Strike 2 2026-12-09T19-40-51Z recording.mp4", game: "Counter-Strike 2", kind: "recording", savedMs: Date.now() - 3 * HOUR, durationS: 724, bytes: 1_310_000_000 },
  { name: "Cyberpunk 2077 2026-12-07T22-02-10Z replay.mp4", game: "Cyberpunk 2077", kind: "replay", savedMs: Date.now() - 50 * HOUR, durationS: 60.2, bytes: 140_000_000 },
];

export function mockRecordings(): RecordingFile[] {
  return mockRecordingList;
}

export function mockDeleteRecording(name: string): void {
  mockRecordingList = mockRecordingList.filter((r) => r.name !== name);
}
