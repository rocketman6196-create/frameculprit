# Changelog

Each version's section becomes its release notes and what the in-app update banner links to. Write for players:
what changed for them, not how.

## Unreleased

- **Recording is easier to find.** It has its own page in the menu (Ctrl+6): start and stop a recording, save
  the instant replay, find your last clip, and all the recording settings, which moved there from Settings. Every
  page also has a Record button at the top, next to the game; while you record it shows the time and a Stop
  button. With no game running it tells you to start one first. Settings is now Ctrl+7.

## 1.2.1 - 2026-12-09

- **Fixed: the recording strip offered a hotkey that didn't work.** When another app already uses your recording
  or replay hotkey, the strip at the top of the window told you to press it anyway. It now says the hotkey is
  taken and points you to Settings; the Record, Stop and Save buttons work either way.
- About: the price line now reads "FrameCulprit is free: no account, no ads."

## 1.2.0 - 2026-12-09

- **Record at the frame rate you choose**: Settings → Recording (it was called Clips) has 30, 60, 120, 144 and
  240 FPS, and a box for any whole number from 15 to 240. Recordings and replay clips play at that rate. They can't
  hold more new frames a second than your screen shows or the game makes; the rest are repeats, and while you record
  FrameCulprit shows how many new frames the file is getting.
- **A Record button**: while a game runs, the top of the window has a Record button. Before, a recording could
  only be started with the hotkey (Alt+Shift+R, which still works).
- **Fixed: a recording that ended right after it started.** With instant replay off, a recording could stop after
  a single frame.
- **Benchmarks are removed**: the timed run on Alt+B, its settings and its strip are gone. Benchmark runs you saved
  before stay in History and still open, compare and delete, and their CSV files are untouched. Sessions are still
  saved after each game, compared with the one before, and any two can be compared.
- "Save every session's sensors to CSV" moved to Settings → General.

## 1.1.0 - 2026-12-08

- **Hitchwise is now FrameCulprit.** Another app already had the old name. Nothing else changed: the update
  replaces Hitchwise with FrameCulprit and your settings, game profiles and session history stay as they are.
- Start menu and desktop shortcuts are made again under the new name. A taskbar pin has to be made again by hand.
- The folders in Documents, Pictures and Videos are renamed from Hitchwise to FrameCulprit the first time
  FrameCulprit saves something there.
- The website moved to frameculprit.pages.dev.

## 1.0.3 - 2026-12-08

- **Integrated graphics show up**: on a PC or laptop with no graphics card, the GPU card was empty. It now shows
  the graphics built into your CPU, with their load and memory in use, and needs no admin rights for it.
- **Playing on the wrong GPU**: if a game runs on integrated graphics while your graphics card sits idle, the GPU
  card switches to the one doing the work and tells you the card is idle. Hover the note for how to fix it.
- **Games on integrated graphics are noticed**: Hitchwise used to watch only the graphics card to tell that a game
  had started.

## 1.0.2 - 2026-12-08

- **New website address**: the Website link opens Hitchwise's new home, hitchwise.pages.dev.

## 1.0.1 - 2026-12-08

- **New icon**: the app, its installer and the share image now show the same Hitchwise mark you see inside the
  app.

## 1.0.0 - 2026-12-08

The first public release.

- **Live performance**: FPS with 1% and 0.1% lows, a 60-second frame-time graph, CPU, GPU, RAM and drive health
  with temperatures and throttle points.
- **Explains why**: the bottleneck check (CPU-bound, GPU-bound, thermal throttling, VRAM full, RAM pressure,
  FPS cap) with what to try, and a cause for each stutter.
- **Background apps** that cost frame rate, with safe one-click closing and "close until the game ends" for sync
  apps.
- **Network**: ping, jitter and packet loss to a server you choose, and which apps use your bandwidth.
- **In-game overlay** (borderless and windowed games) with four layouts and a hotkey.
- **Profiles** per game and **session reports** compared with your last session.
- **PC check**: refresh rate, monitor port, PCIe link, RAM XMP/EXPO and channels, power plan, Game Mode and more.
- **Benchmarks**: press Alt+B in a game to record a timed run, with every frame time and a row of sensors per second
  saved as CSV.
- **A/B compare** any two runs, with a frame-time percentile chart, and see what changed in between (graphics driver,
  Windows build, game version).
- **Share** a session or benchmark as an image for Discord or Reddit.
- **Alerts** in the overlay (and optionally Windows notifications) for throttling, full VRAM, low RAM, a CPU or GPU at
  its temperature limit, and ping spikes.
- **FPS cap in the NVIDIA driver** per game, set from the game's profile, with nothing added to the game.
- **Tuning** (off until you turn it on, needs admin): fan curves for graphics card and motherboard fans, and the
  NVIDIA power limit and clock offsets. Every change is undone after 15 s unless you keep it, and everything goes
  back to stock when Hitchwise closes or crashes, or the graphics driver resets.
- Works on PCs with integrated graphics next to the real card (Ryzen 7000 and newer, laptops): Hitchwise shows
  and tunes the discrete card.
- **Clips**: instant replay (save the last 15 s to 2 min with Alt+Shift+S) and recording (Alt+Shift+R), with game
  sound, encoded by your graphics card.
- **Auto-update**, crash files and **Copy diagnostics** for bug reports.
- Never injects into games, hooks DirectX or Vulkan, or reads a game's memory.
