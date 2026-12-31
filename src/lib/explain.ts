import type { Missing } from "../bindings/Missing";

/** One-line, plain-English explanations shown on hover for every metric. */
export const EXPLAIN = {
  fps: "Frames per second, averaged over the last few seconds. Higher is smoother.",
  frameGen:
    "Frame Generation (DLSS, FSR or XeSS) adds frames between the ones your game renders. They make motion look smoother, but the game doesn't react any faster: that follows the rendered frames. FrameCulprit tells them apart by their timing. If they are spaced as evenly as rendered frames it can't, and shows one number.",
  hiddenFrames: "The game sent these frames to Windows, but another frame replaced them before your screen showed them. They aren't counted in the FPS.",
  dlss: "Nothing can tell what your FPS would be without DLSS while DLSS is on, so each mode is measured on its own: 5 seconds to get back to the game, then 30 seconds of its frames. FrameCulprit doesn't change the game's settings and can't see which mode is set.",
  dlssShown: "Average frames your screen got each second, generated ones included.",
  dlssGain: "FPS on screen compared with the row without DLSS.",
  fpsCap: "A frame-rate limit (in-game, driver, RTSS or V-Sync), detected when frame times sit on one value while the GPU has time to spare.",
  low1: "1% low: the frame rate of your slowest 1% of frames. Shows how bad the dips feel.",
  low01: "0.1% low: your rarest, worst hitches. Far below the average means you'll notice stutter.",
  frameTime: "Time between frames in milliseconds (1000 ÷ FPS). Lower and steadier is better.",
  graph: "Every frame of the last 60 seconds. Dashed lines mark stutters: frames that took more than 2.5× the usual time, labelled with what else happened on the PC at that moment.",
  stutters: "Stutters: single frames that took more than 2.5× as long as usual. You feel these as hitches.",
  gpuBusy: "How much of each frame the GPU spent working. Near 100% means the GPU sets your frame rate.",
  presentMode: "How Windows shows the game's frames. Exclusive fullscreen and direct (independent) flip have the lowest latency; composed adds about a frame.",
  confidence: "How sure the verdict is: how consistently its rule held over the last 10 seconds, and whether PresentMon's per-frame timing agrees.",
  engine: "FrameCulprit checks a rolling 10-second window once a second. A rule needs to hold for 6 of those seconds, and a new verdict has to hold for 3 seconds before it replaces the old one. Problems (throttling, full VRAM, RAM pressure) win over limits (cap, CPU, GPU).",
  impact: "How much this app is likely costing your game, from its CPU, GPU and RAM use over the last 10 seconds. It counts for more when it uses what your game is short of.",
  appCpu: "Share of your whole CPU, averaged over 10 seconds (the same scale as Task Manager).",
  appGpu: "GPU use on its busiest engine, averaged over 10 seconds (the same as Task Manager's GPU column).",
  appRam: "Memory the app holds for itself, across all its processes.",
  closeAllSafe: "Closes apps with medium or high impact that aren't protected and are unlikely to hold unsaved work (editors, office apps and recorders are left alone). You confirm the list first.",
  ping: "Round-trip time to the server you picked, averaged over the last 10 seconds. Lower is better.",
  jitter: "How much ping changes from one second to the next. High jitter feels like rubber-banding even when ping is low.",
  loss: "Share of pings in the last minute that never came back. Any loss can cause teleporting or missed shots.",
  pingApprox: "Game servers usually ignore ping, so FrameCulprit pings a server in the same region instead. It's a close guide to what the game sees, not the exact number.",
  throughput: "Everything your PC is downloading (↓) and uploading (↑) right now, across all apps.",
  overlayExclusive: "In exclusive fullscreen the game owns the screen and no other window can be drawn on top. Borderless (or windowed fullscreen) has the same latency on modern Windows and lets the overlay show.",
  history: "History: a report for every game session over a minute long, each compared with the one before it. Pick any two to compare.",
  tuning: "Tuning: fan curves, and your graphics card's power limit and clock offsets. Off until you turn it on; every change is undone after 15 s unless you keep it.",
  setup: "PC check: settings outside your games that cost frame rate, such as the monitor's refresh rate, RAM speed and the graphics card's slot.",
  profile: "What FrameCulprit does when this game starts, all undone when it ends.",
  driveTemp: "Drive temperature as the drive reports it to Windows. SSDs slow themselves down when they get too hot; hard drives last longest when kept cool.",
  driveSpeed: "How fast the drive is reading and writing right now, and the share of time it was busy. A drive near 100% busy while you play can cause loading hitches.",
  driveSpace: "Space used across this drive's letters. Windows and SSDs both slow down when a drive is nearly full.",
  gameSource: "Detected from FrameCulprit's list of known games, your own list, or because a full-screen app kept the GPU busy.",

  cpuTemp: "CPU package temperature. Near the red mark the CPU slows itself down to stay safe.",
  cpuLoad: "How busy the CPU is across all cores. Games often max out one core first, so the busiest core is shown too.",
  cpuClock: "Average effective clock speed right now, including boost. Same figure as Task Manager's “Speed”.",
  cpuPower: "Power drawn by the CPU package, in watts. More power means more heat.",

  gpuTemp: "GPU core temperature. Near the red mark the GPU lowers its boost clocks.",
  gpuLoad: "How busy the GPU is. Near 100% in a game is normal: it means the GPU is setting your frame rate.",
  hotspot: "The hottest point on the GPU chip, usually 10–20° above core temperature.",
  idleCard:
    "The graphics built into your CPU are doing the work, and your graphics card isn't. On a desktop, plug the monitor into the card, not the motherboard. On a laptop, choose High performance for the game in Windows Settings → System → Display → Graphics.",
  vram: "Video memory in use out of the card's total. Running out causes stutter and blurry textures.",

  ramUsed: "Memory in use by everything on the PC right now.",
  ramSplit: "Game: the detected game. Apps: other programs you run. Windows: system processes, drivers and the kernel.",
  ramSpeed: "The rate your RAM transfers data, in megatransfers per second (MT/s).",
  ramFree: "Memory available right now, including cache Windows can hand back instantly.",
  paging: "Data Windows had to read back from disk because RAM ran short (over 85% used). Sustained paging causes stutter.",
  channel: "Dual-channel doubles memory bandwidth compared with a single stick. “Likely” means Windows didn't say for sure.",

  peak: "Hottest reading since FrameCulprit started.",
  footprint: "Everything FrameCulprit started counts here: the app, its window (WebView2) and the sensor helper.",
  safe: "FrameCulprit only reads OS counters and hardware sensors. It never touches game memory.",
} as const;

export function throttleHint(measured: boolean, unitLabel: string): string {
  const source = measured ? "reported by the CPU" : "typical for this hardware";
  return `Throttle point (${unitLabel}, ${source}): above this the chip cuts its speed to protect itself.`;
}

export const MISSING_TEXT: Record<Missing, string> = {
  needsAdmin: "Needs admin rights. Restart FrameCulprit as administrator to read this.",
  needsPawnIo: "Needs the PawnIO driver (signed, open source). Install it, then restart FrameCulprit.",
  driverDisabled: "You turned off the kernel driver in Settings, so this can't be read.",
  sensorsStarting: "Sensors are starting…",
  sensorsUnavailable: "The sensor helper isn't running right now.",
  notSupported: "Your hardware doesn't report this.",
};

/** Short call to action shown under a missing headline value. */
export const MISSING_SHORT: Record<Missing, string> = {
  needsAdmin: "Run as admin for CPU temperature",
  needsPawnIo: "Install PawnIO for CPU temperature",
  driverDisabled: "Kernel driver off in Settings",
  sensorsStarting: "Sensors starting…",
  sensorsUnavailable: "Sensor helper not running",
  notSupported: "Not reported by this hardware",
};

export const PAWNIO_INSTALL = "winget install namazso.PawnIO";
