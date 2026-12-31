# FrameCulprit

A Windows desktop app that explains game performance: live FPS and frame times, CPU, GPU and RAM health,
what causes stutter, and which background apps hurt your game.

**It never injects into games or hooks DirectX or Vulkan.** It reads only from the OS (ETW, performance
counters, `NtQuerySystemInformation`) and hardware sensors (LibreHardwareMonitor). It sends no telemetry. Its only
network traffic is a once-a-second ping to a server you choose in the Network panel (off until you pick one) and a
daily check for a new version on GitHub (Settings → About; can be turned off).

**[Download the latest version](https://github.com/rocketman6196-create/frameculprit/releases/latest/download/FrameCulprit-setup.exe)**
· [All versions and release notes](https://github.com/rocketman6196-create/frameculprit/releases)
· [Report a problem](https://github.com/rocketman6196-create/frameculprit/issues/new/choose)
· Website: [frameculprit.pages.dev](https://frameculprit.pages.dev/)

FrameCulprit is free and open source under the [MIT licence](LICENSE). To build it yourself, see
[Build and run](#build-and-run) and [Tests](#tests).

> Status: **16 phases built**, version 1.4.0. Live CPU, GPU and RAM cards, game detection, live FPS with 1% / 0.1% lows, the
> 60-second frame-time graph, the bottleneck check, stutter causes, the background apps table, the network panel,
> the in-game overlay, per-game profiles, session reports, a per-user installer, "Start with Windows" and the PC
> check, plus auto-update, log and crash files, Settings → About, CI, releases with signed updates (the installer itself isn't code-signed yet), the website, A/B compare of sessions, a timeline of each session, the apps that keep turning up at a game's stutters and its frame rate over time, alerts, the driver FPS cap, an Xbox Game Bar widget, and recording at a frame rate you choose, with instant replay. See [docs/DECISIONS.md](docs/DECISIONS.md).

## Install

Run `FrameCulprit_<version>_x64-setup.exe`. It installs for your account only (to
`%LOCALAPPDATA%\FrameCulprit`), so it needs no admin rights, and adds a Start menu entry and, optionally, a desktop
shortcut. If the PawnIO driver isn't installed, it offers to install it with winget (Windows asks for admin for that
step). Say no and everything except CPU temperature and power still works.

Uninstall from Settings → Apps. Tick "Delete the application data" to also remove your settings, profiles and
session history. The installer isn't code-signed yet, so SmartScreen may warn the first time.

## Updates

FrameCulprit looks for a new version a minute after it starts and then once a day, at
`github.com/rocketman6196-create/frameculprit` (this repository: the source, the installers and the release
notes). It sends nothing about you or your PC: it downloads a small `latest.json` and, when there's a
new version, the installer.

- The download is checked against FrameCulprit's update signing key before it's used. A file that doesn't match is
  never installed.
- Nothing installs on its own. When the download is ready, a banner offers **Restart to update**. It's hidden while
  a game runs, and FrameCulprit refuses to restart mid-game even if asked. The installer runs without a window
  (`passive`, per-user, no admin) and starts the new version; settings, profiles and history stay.
- Before the installer replaces it, FrameCulprit saves the running game's session and undoes its profile, the same as
  when you quit.
- **Settings → About**: the version, **Check now**, and **Check for updates automatically** (on by default).
  Development builds never check on their own.

## Logs and bug reports

Logs go to `%LOCALAPPDATA%\com.hitchwise.app\logs` (`frameculprit.log`, rolled over at 1 MB, the last 5 kept).
If FrameCulprit crashes, it writes `crash-<time>.txt` there first, with the message, where it happened and a
backtrace. Nothing is sent anywhere.

Settings → About → **Copy diagnostics** puts a short report on the clipboard for a bug report: FrameCulprit and
Windows versions, CPU, each GPU with its driver, RAM size, admin, PawnIO, sensor helper and frame-capture status, the
game running, tuning, what works on the PC (which Windows Graphics Capture options clips can use, what tuning can
control), and the newest crash file. Your home folder and user name are replaced with `%USERPROFILE%` and
`<user>`. **Report a problem** opens a new issue on this repository, and **Open logs folder** opens the
folder in Explorer.

To test the crash file in a development build, start it with `FRAMECULPRIT_CRASH_TEST=1`.

Beta testing (the hardware and Windows versions still to check, and how testers report) is in
[docs/BETA-TESTING.md](docs/BETA-TESTING.md); launch post drafts are in [docs/announce/](docs/announce/).

## Price

FrameCulprit is free: no account, no ads.

## Footprint

Measured on the test PC (i5-14400, 16 logical processors) with `scripts/measure-footprint.ps1`: the whole process
tree (FrameCulprit, WebView2, the sensor sidecar), private working set, averaged over 60 s, without admin.

| Situation | CPU | RAM |
|---|---|---|
| Dashboard open, no game | 0.53% | 124 MB |
| Dashboard minimised, no game | 0.22% | 51 MB (settles at about 43 MB) |
| Game running, dashboard minimised, overlay shown | 0.24% | 112 MB |

Budget: under 1% CPU and under 150 MB while a game runs. A minimised dashboard sleeps: its WebView is hidden,
suspended and asked to use less memory, and it gets no updates until it's restored. These runs had no admin and
no frame capture. Running as admin adds about 24 MB (the sensor sidecar also reads CPU sensors through PawnIO);
PresentMon, which frame capture adds, wasn't part of this measurement.

## Start with Windows

Settings → Startup → **Start with Windows** (off by default) adds FrameCulprit to your account's startup apps.
It starts minimised on the taskbar, without taking focus, and its dashboard sleeps until you open it. It starts
without admin rights. Turning it off, or uninstalling, removes the entry. If you disable it in Task Manager's
Startup tab, turning it on again in FrameCulprit re-enables it.

## Requirements

- Windows 10 or 11, x64
- [Rust](https://rustup.rs) (stable, MSVC toolchain) and Visual Studio 2022 Build Tools with the C++ workload
- Node.js 20+ and [pnpm](https://pnpm.io)
- [.NET 10 SDK](https://dotnet.microsoft.com/download/dotnet/10.0) (for building the sensor sidecar)
- WebView2 runtime (preinstalled on Windows 11)

Optional, for CPU temperature and power:

- Run FrameCulprit **as administrator**, and
- install the signed, open-source **PawnIO** driver: `winget install namazso.PawnIO`

Without these, FrameCulprit still shows GPU temperatures, CPU load and clock, RAM and everything else. It says
in plain English what's missing and how to get it.

For frame timing (FPS, lows, frame-time graph):

- Run FrameCulprit **as administrator**, or
- click **Allow without admin (one-time)** on the Frames card. That adds you to Windows' "Performance Log Users"
  group with one admin prompt. Sign out and back in once, and frame timing works without admin from then on.

## Game detection

FrameCulprit watches the foreground window (geometry and process name only) and detects a game when:

1. its process is on the built-in list (`src-tauri/crates/core/data/known_games.json`: Valorant, CS2, Apex and
   about 30 more), or on **your list** (Settings → Your games), or
2. it fills the screen (exclusive or borderless) and the GPU stays at 60% load or more for 5 seconds. Browsers,
   video players, launchers and editors are excluded.

A detected game stays detected while you alt-tab, until its process exits. PresentMon then captures that one
process by its ID.

## Bottleneck check

Once a game has run for 5 seconds, the Bottleneck card says what limits the frame rate, how sure it is, and what
to try. It looks at a rolling 10-second window. A rule fires when it held for 6 of those seconds:

| Verdict | Rule |
|---|---|
| Thermal throttling | CPU or GPU at its throttle point for 3+ s, or its clock more than 10% under its best this session under steady load (called a power limit when temperatures are fine) |
| VRAM full | VRAM over 95% and at least one stutter in the last 10 s |
| RAM pressure | RAM over 90% used, or over 85% with Windows reading memory back from disk; names the background app using the most RAM |
| FPS-capped | FPS within 3% of a detected cap, GPU under 90% and no core over 95% |
| CPU-bound | GPU under 85%, below any cap, and a CPU thread near 100% (busiest core 90%+, or PresentMon showing the game's CPU work fills 90%+ of each frame) |
| GPU-bound | GPU 95%+ and CPU under 80% |
| No single bottleneck | None of the above; low confidence |

Problems (the first three) outrank limits. A new verdict has to hold for 3 seconds before it replaces the shown
one. **Why?** lists each check with its measured value; **Show settings to change** gives hand-written tips for
VALORANT, CS2 and Apex, and generic ones for other games.

**Stutter causes.** While a game runs, FrameCulprit samples every process's CPU and I/O, total CPU, disk and
network 4 times a second. Each stutter is compared with the half-second either side of it and the 4 seconds
before: a background app waking up, a CPU spike, a disk or network burst, or the game's own CPU jumping (labelled
*possible* shader compile). The biggest burst wins. If nothing stands out, the frame's own timings say where the time went: *the GPU took
longer* or *the game took longer*, when that part makes up at least half of the extra time. Otherwise the stutter is
labelled unknown.

## DLSS and Frame Generation

**Rendered and generated frames.** With Frame Generation on (DLSS, FSR or XeSS), the Frames card shows what is on
screen and how it's made up: "54 FPS on screen", "22 rendered + 32 generated". Lows, frame time, stutters, the
graph and the bottleneck check go by the rendered frames. FrameCulprit tells them apart by their timing: a generated
frame that follows a rendered one within 1.5 ms. Generated frames spaced as evenly as rendered ones can't be told
apart from outside the game, and then there is one number. Frames that never reach the screen aren't counted.

**DLSS comparison**, on the Live page: three rows, *Without DLSS*, *With DLSS* and *DLSS + Frame Generation*. While DLSS
is on, nothing can tell what the FPS would be without it, so each is measured on its own. Set the mode in the game,
press **Measure**, go back to the game within 5 seconds and play for 30. Use the same spot each time. Results are kept
per game. FrameCulprit doesn't change the game's settings and can't see which mode is set, but it warns when it sees
generated frames in the first two rows, or none in the third.

## Background apps

In Pro mode, a table lists the other apps running (all of an app's processes together) with their CPU, GPU and
RAM use averaged over 10 seconds, and an impact rating: High, Medium or Low. Thresholds halve for whatever the
game is short of: CPU while it's CPU-bound, GPU while it's GPU-bound, RAM under RAM pressure. Windows' own
processes, the game and FrameCulprit never appear.

- **Close** asks the app to exit the way Windows does when you sign out (Restart Manager), so it can save first.
  If it refuses, FrameCulprit offers **Force close**, with a second confirmation.
- **Close until game ends** (sync apps such as OneDrive, Dropbox and Google Drive, while a game runs) closes the
  app and reopens it when the game exits. It's reopened through Explorer, so it never runs as admin, and the list
  is saved to disk so a crash can't leave it closed.
- **Close all safe (n)** closes apps with medium or high impact that aren't protected and are unlikely to hold
  unsaved work. Editors, office apps and recorders are left out.
- Nothing is closed without a confirmation dialog.
- **Protected** apps are never offered for closing. The list starts with Discord, antivirus and audio software and
  is editable in Settings. Anti-cheat is always protected, and so are game launchers while a game runs.

## Network

- **Ping, jitter and packet loss** to a server you pick: one of 19 regional AWS endpoints (the same regions many
  game servers run in), Google or Cloudflare DNS, or your own host. FrameCulprit sends one small ICMP echo a second
  and nothing at all until you choose. Game servers usually ignore ping, so the number is labelled approximate.
  Quality is Good under 60 ms, 10 ms jitter and no loss, and Poor from 120 ms, 25 ms jitter or 2% loss.
- **Throughput** (down and up) comes from the network adapters' counters and works without admin.
- **Per-app bandwidth** comes from the kernel's network events (ETW) and needs the same permission as frame
  timing: admin, or the one-time "Allow without admin". It counts bytes per process; packet contents are never
  read.
- **Bandwidth hogs**: an app moving 8 Mbps or more (averaged over 5 s) gets a warning row, such as "OneDrive is
  uploading at 38 Mbps", with the same Close or "Close until game ends" action and confirmation as the apps
  table. For a launcher like Steam, it suggests pausing the download instead. Without per-app data, a total of
  8 Mbps or more is still flagged.

## In-game overlay

While a game is detected, a small panel (264 px wide) sits in a corner of the game's monitor. It's a separate,
transparent, always-on-top window that ignores the mouse and never takes focus, so the game keeps all input.
It doesn't hook the game, so it shows over **borderless and windowed** games only; in exclusive fullscreen no
window can be drawn on top, and the Frames card says so.

- **Layouts** (Settings → In-game overlay): Standard (FPS, 1% / 0.1% lows, a 10-second frame-time sparkline,
  CPU °, GPU °, RAM %, ping), Esports minimal (FPS, 1% low, ping), Streamer (big numbers on a solid panel) and
  Everything (adds frame time, loads, jitter and stutters).
- **Corner**: any of the four.
- **Hotkey** (Alt+F by default, rebindable): switches between the overlay and the full panel. It uses Windows'
  `RegisterHotKey`, not a keyboard hook, so FrameCulprit never sees other keystrokes. While FrameCulprit runs, the
  hotkey goes to FrameCulprit instead of other apps (Alt+F opens File menus elsewhere; pick another key if that
  matters to you).
- The overlay window only exists while a game is detected; it's about 17 MB of RAM and no measurable CPU.

## Drives

In Pro mode, the Drives card lists every physical drive with its model, type (NVMe SSD, SATA SSD, hard drive,
USB), drive letters and space used, plus:

- **Read and write speed** and **% busy**, from Windows' PhysicalDisk counters, every second.
- **Temperature**, from Windows' own storage temperature query (the one Settings → Disks uses). It needs no
  admin. Some drives, mostly older hard drives, don't report one this way and show "—".
- **Status**: Hot from 70 °C for NVMe SSDs, 65 °C for SATA SSDs and 55 °C for hard drives (or the drive's own
  warning limit, if lower), and Warm from 10 °C below that.

SSD temperatures are read every 2 seconds. A hard drive's temperature is only read while it has been busy in
the last minute, so FrameCulprit never wakes a sleeping drive.

## PC check

The checklist button in the top bar checks settings outside your games that cost frame rate, and says how to fix
each one. It runs once when FrameCulprit starts (the button shows a red count when something needs fixing) and again
each time you open it. It only reads: nothing is changed, and **Open in Windows Settings** opens the right page for
you to change it yourself.

| Check | Needs fixing | Worth trying |
|---|---|---|
| Refresh rate, per monitor | At least 5 Hz and 8% below the fastest rate offered at its resolution (60 Hz on a 144 Hz monitor) | |
| Monitor port (desktops with a graphics card) | Every monitor is on the processor's built-in graphics | Some are |
| PCIe link of the graphics card | Fewer lanes than the card supports (x8 or x4 instead of x16) | |
| Graphics driver | | 6 months old or more |
| RAM speed | Below the speed in the kit's part number or the modules' own maximum (XMP/EXPO off) | At the standard speed (DDR5-4800, DDR4-2666 or lower) with no readable rating |
| RAM channels | One module, or all modules on one channel | |
| Power | On battery, the Power saver plan, or power mode "Best power efficiency" | |
| Game Mode, Game Bar background recording, mouse acceleration | | Game Mode off, "Record what happened" on, "Enhance pointer precision" on |
| Hardware-accelerated GPU scheduling, optimisations for windowed games | | Off (only shown when Windows has recorded a choice) |
| Space on the Windows drive | Under 10 GB free | 90% full and under 50 GB free |

Everything is read without admin: display modes, the device tree (PCIe link width, driver), the SMBIOS memory
table and a few registry values. The whole check takes about 50 ms.

## Profiles and session reports

**Profiles** (click "Profile: …" in the top bar). Each game can have its own profile, and a Default profile
covers games without one. When the game starts, FrameCulprit:

- closes the listed apps the way Windows does at sign-out (never protected ones), and optionally reopens some
  when the game ends (for sync apps);
- lowers the listed apps to below-normal CPU priority (never the game);
- switches to the chosen power plan;
- uses the chosen overlay layout;
- remembers the FPS cap you set in the game. It reminds you when the game isn't holding it, and the bottleneck
  check uses it when it can't detect a cap.

These happen without a prompt each time; you agreed to them when you saved the profile. All of it is undone when
the game ends, and the power plan and priorities are also restored at the next start if FrameCulprit crashed.

**Session reports.** When a game that ran for at least a minute closes, FrameCulprit saves a report: duration,
average FPS, 1% and 0.1% lows over the whole session, stutters with their causes, peak CPU and GPU temperatures,
RAM peak and the most common bottleneck verdict. It's compared with the previous session of the same game. A
strip on the dashboard links to it, and the history button (clock icon) lists every session.

**Session timeline.** A report also shows the session from start to end: FPS with its worst dips, CPU and GPU
temperature, and load, with each stutter marked under the FPS graph. Hover, or focus it and use the arrow keys, to read
the values at a moment and the cause of the nearest stutter. It holds a point a second for the first 20 minutes;
longer sessions get wider steps, so at most 1,200 points are saved. Time when the game showed no frames, such as while
it's minimised, is a gap. Sessions saved before this feature have none.

**Games.** History → Games looks at one game's sessions together:

- *Keeps turning up at stutters*: apps found at 5 or more stutters, in at least 2 of the last 10 sessions, and clearly
  more often than at ordinary moments of the same sessions. Every two seconds FrameCulprit runs the stutter check at a
  moment without a stutter, so an app that is always busy can be told from one that gets busy when the game
  stutters. They're suspects, not proof. **Lower its priority** and **Close it while I play** open the game's profile
  with the app filled in; nothing changes until you save. There is no button for Windows' own processes, services and
  protected apps. The game's own disk loading is listed apart.
- *Frame rate from session to session*: average FPS (rendered frames) and 1% low of up to 50 sessions, marked where the
  driver, Windows, the game's version, the hardware or the profile changed. With 3 or more sessions on both sides of a
  change, none of them across another change, and a difference of 10% or more that is also over twice what the sessions
  usually differ, it says so: "since the driver changed", which doesn't mean because of it.

Culprits need sessions saved by 1.4.0 or later, the graph those saved by 1.3.0 or later.

Profiles and sessions are stored in `hitchwise.db` (SQLite) in `%LOCALAPPDATA%\com.hitchwise.app`.

## A/B compare

**What changed in between.** Every session records what it ran on: processor, graphics card and driver version,
Windows build, and the game's version (read from its executable file; the game's process is never opened). A
comparison lists what differs, such as "Graphics driver: 32.0.15.6094 → 32.0.15.6614".

**A/B compare.** History → **Compare two runs (A/B)**, pick any two (even of different games), then **Compare**.
The newer one is "this run". Besides the table, a chart shows the frame rate at each percentile of frames for both
runs, from the median to the 0.1% low, so you can see which one was smoother, not only faster.

**Share.** A report's **Copy image** puts a 1200×630 card (game, average FPS, 1% and 0.1% lows, hardware and driver)
on the clipboard for Discord or Reddit; **Save image** writes it to `Pictures\FrameCulprit`.

**Session CSVs.** Settings → General → *Save every session's sensors to CSV* (off by default) writes one row a
second (FPS, 1% low, CPU load, busiest core, clocks, temperatures, power, VRAM, RAM, the game's RAM, ping) for every
session to `Documents\FrameCulprit\Sessions`. A report lists its files with **Show in folder**.

**Benchmarks** (a timed run on Alt+B) were removed in 1.2.0. Runs saved before still show in History, marked
*Benchmark*, and still open, compare and delete; their CSV files stay in `Documents\FrameCulprit\Benchmarks`.

## Alerts

While a game runs, the overlay flashes a short line for 8 seconds when something starts costing frames (Settings →
Alerts; each kind can be turned off):

| Alert | When |
|---|---|
| Throttling | The bottleneck check says a part is throttling (heat or power limit) |
| VRAM full | The bottleneck check says VRAM is full and frames hitch |
| RAM running out | The bottleneck check sees RAM pressure; says how full RAM is and names the app using the most |
| CPU / GPU at its limit | For 5 s: CPU at 5 °C under its throttle point, GPU at its throttle point (or your own numbers) |
| Ping / packet loss | For 5 s: ping at or above 120 ms (adjustable) or 5% loss, to the server you picked |

Each kind then stays quiet for 5 minutes, and longer after each repeat in the same game (10, 20, then 40). **Also show a Windows notification** (off by default) sends the same text
as a notification; Windows holds notifications back during fullscreen games until you alt-tab. Alerts only reuse
what FrameCulprit already measures.

## Recording and instant replay

Settings → **Recording**:

- **Recording**: **Alt+Shift+R** starts recording the game and stops it again, and so does the **Record** button
  at the top of the window while a game runs. The overlay shows a red REC with the time; the strip in the window
  shows the time and how many new frames a second the file is getting.
- **Frame rate**: 30, 60 (the default), 120, 144 or 240 FPS, or any whole number from 15 to 240. Files play at the
  rate you choose. They can't hold more new frames a second than your screen shows or the game makes: the encoder
  repeats frames to fill the rest, and the strip then says, for example, "60 of 144 FPS". Higher rates make larger
  files.
- **Instant replay** (off by default): while a game runs, FrameCulprit keeps the last 15 s, 30 s, 1 min or 2 min ready.
  **Alt+Shift+S** saves them as an MP4. The dashboard says how many seconds are ready, and the overlay shows "Clip
  saved".
- Both hotkeys can be changed; FrameCulprit keeps them different from the overlay hotkey.
- **Quality**: Small, Balanced or Best (about 0.10 / 0.17 / 0.28 bits per pixel per frame at 60 FPS; other rates
  scale by (rate / 60)^0.75); H.264 MP4 at the game window's resolution, with game and system sound (AAC 48 kHz)
  unless turned off. The microphone isn't recorded.
- Files go to `Videos\FrameCulprit` (or a folder you choose), named `<game> <time> replay.mp4` / `recording.mp4`.
  Recording refuses to start with less than 2 GB free.
- **History → Recordings** lists them, newest first, with their length and size: **Play** opens one in your own
  video player, **Show in folder** selects it in Explorer, and **Delete** moves it to the Recycle Bin. Only files
  with FrameCulprit's own names are listed or touched, so a folder shared with other videos is safe.

How it works: Windows Graphics Capture delivers the game window's frames (the OS capture API OBS also uses; no
injection, and only the game's window, so FrameCulprit's overlay and other apps are never in a clip). Windows only
lends each picture, so it's copied on the graphics card at once, into the slot of an even timeline it was shown
closest to; a slot with no new picture repeats the last. The card's H.264 encoder writes them through Media
Foundation. System sound comes from WASAPI loopback and is placed by its own timestamps. Replay writes
4-second segment files to `%LOCALAPPDATA%\com.hitchwise.app\replay` and keeps just enough of them; saving closes the
current segment and joins the newest ones with Media Foundation without re-encoding (about 3 seconds). Capture only
runs while a game is detected and replay or a recording is on. Changing the frame rate restarts capture (a
recording in progress keeps its rate until it ends).

Measured on a Core i5-14400 with an RTX 3060, recording a test window. With the screen at 60 Hz, asking for 30, 50
and 60 FPS gave files of 30.0, 50.0 and 60.0 FPS, and asking for 144 gave a 144 FPS file with 60 new frames a
second. Ten minutes at 60 FPS with instant replay on as well: 59.9 different pictures a second, none lost, sound
within 20 ms of the picture, about 1% of the CPU. Rates above 100 haven't been measured: this screen doesn't go
higher. `scripts/check-recording.ps1` counts the different pictures in a recording, and
`cargo run --example test-window` (in `src-tauri`) draws a numbered moving picture to record.

Limits: a minimised game produces no frames; games in true exclusive fullscreen may record black (use borderless).

## Xbox Game Bar widget (fullscreen games)

FrameCulprit's overlay is a normal window on top of the game, so it can't appear over **exclusive fullscreen**. For
those games there's a separate widget for Xbox Game Bar (`gamebar-widget/`, a small UWP app with no capabilities):
press **Win+G**, choose **FrameCulprit** in the Widget menu, and pin it. It shows the same numbers as the overlay: FPS,
1% and 0.1% lows, CPU and GPU temperature, RAM, ping and the latest alert.

FrameCulprit feeds it by writing `frameculprit.json` into the widget's own `LocalState` folder once a second while a game
runs (only if the widget is installed). The Frames card points to the widget when a game runs in exclusive
fullscreen. It will be published on the Microsoft Store; building, local testing and Store steps are in
[gamebar-widget/README.md](gamebar-widget/README.md).

## FPS cap in the graphics driver

A game's profile has an **FPS cap**. With **Set this cap in the graphics driver** on, FrameCulprit writes it into the
NVIDIA driver's own profile for that game, the same setting as *Max Frame Rate* in NVIDIA Control Panel. The driver
enforces it, nothing is added to the game, and it stays set (even when FrameCulprit isn't running) until you turn it
off. The profile editor shows the cap the driver applies to the game now.

- It's written when you save the profile, not at every game start, so there's nothing to undo if FrameCulprit closes.
- Games the driver already has a profile for keep it; the cap is added to it. Otherwise FrameCulprit creates a profile
  named `FrameCulprit: <game>.exe`, and deletes it again when you turn the cap off.
- On the test PC's driver (580.88) this works without admin. Drivers that refuse get one UAC prompt: FrameCulprit runs
  itself elevated and hidden with `--nv-fps-cap "<game>.exe" <fps>`, which makes the change and exits.
- **AMD and Intel**: not automatic. The profile editor says where to set the same cap (AMD Software: Frame Rate
  Target Control or Radeon Chill; Intel Graphics Software: frame limiter).

## Fan curves and GPU tuning

The fan button in the top bar opens **Tuning**. It's off until you turn it on, and it only writes anything while
FrameCulprit runs **as administrator** (Windows allows nothing less). Without admin you can look but not change.

- **Graphics card (NVIDIA)**: power limit (the card's own range, e.g. 100-170 W on an RTX 3060), and core and memory
  clock offsets, through **NVML**, NVIDIA's documented management library that ships with every driver. Offsets need
  driver 555 or newer. FrameCulprit limits them to -500..+300 MHz (core) and -1000..+2000 MHz (memory, in NVIDIA's
  units, as `nvidia-smi` reports them) on top of the card's own limits.
- **Fans**: each fan on **Auto** (the motherboard or graphics driver decides, as without FrameCulprit), **Fixed** or a
  **Curve**: up to 8 points from temperature to speed, following the CPU, the GPU, the GPU hot spot or whichever of
  CPU and GPU is hotter. Each has a floor ("never below") and a critical temperature where it runs at 100%, in Fixed
  mode too. Fans speed up at once and slow down by at most 4% a second, only once the temperature is 3 °C below where
  they sped up. If the temperature can't be read, the fan goes back to Auto.
  - NVIDIA cards' fans (all of a card's fans together) through NVML; NVIDIA's minimum is usually 30%, so a curve
    can't stop them. Motherboard fan headers through LibreHardwareMonitor's fan controllers, which need PawnIO.
    AMD cards' fans through LibreHardwareMonitor too.
  - Settings are saved in **fan sets**. A game's profile can switch to another set while that game runs.
- **AMD and Intel cards**: no clock or power tuning yet; the drawer says where to do it (AMD Software → Performance →
  Tuning; Intel Graphics Software).

Safety:

- **Every change asks "Keep these settings?"** and goes back to the previous settings after 15 s without an answer.
  The countdown runs in the backend, so it reverts even if the window is minimised or the screen froze.
- **Reset to stock** is always at the top of the drawer.
- **Only while FrameCulprit runs.** Everything goes back to stock when FrameCulprit closes, when Windows signs out or
  shuts down, and when FrameCulprit crashes: the sensor helper does the writing, and when FrameCulprit's end of its pipe
  closes (Windows closes it even after a crash) it puts back everything it changed before exiting. It also goes back
  to stock by itself if FrameCulprit stops answering for 10 s.
- **A graphics driver reset** (the driver recovering from a crash, usually an offset too far) is noticed within a
  second: FrameCulprit stops tuning the card, says so, saves stock values and turns off "Apply when FrameCulprit starts".
- **Applying at start** is opt-in and only for settings that have survived a session: they ran at least 5 minutes and
  through the end of a game or a clean exit, without a crash or a driver reset. If FrameCulprit or Windows stops while
  tuning is applied, the next start resets everything and turns "Apply when FrameCulprit starts" off until you turn it
  on again. Settings made for one graphics card are never applied to another.

## Build and run

```powershell
pnpm install

# Development: builds the sensor sidecar if needed, then starts Vite and the app with hot reload.
pnpm tauri dev

# Release build and installer (src-tauri/target/release/bundle/nsis/FrameCulprit_<version>_x64-setup.exe):
pnpm tauri build

# Release build only, without the installer:
pnpm tauri build --no-bundle
.\src-tauri\target\release\frameculprit.exe
```

**Releases** are built by GitHub Actions when a `v*` tag is pushed and published to the public
`frameculprit` repository with the updater's signature and `latest.json`. Every push and pull request runs
CI (`.github/workflows/ci.yml`). See [docs/RELEASING.md](docs/RELEASING.md) for the one-time setup, the steps for
each release, and how to try them locally with `scripts/make-release.ps1 -DryRun`.

`pnpm sidecars` publishes the .NET sidecar to `src-tauri/binaries/` (skipped when it's up to date; use
`scripts/build-sidecars.ps1 -Force` to rebuild). It also downloads Intel PresentMon 2.6.0 (MIT) once, and fails
the build if its SHA-256 or Intel signature doesn't match the pinned values in `scripts/fetch-presentmon.ps1`.
Tauri copies both next to `frameculprit.exe`.

The installer is Tauri's NSIS template plus `src-tauri/windows/installer-hooks.nsh` (the PawnIO offer and startup
clean-up). The first `pnpm tauri build` downloads NSIS. Release builds also run `pnpm notices`, which writes
`src-tauri/gen/THIRD-PARTY-LICENSES.txt` (shipped in the install folder) from the licence files of every bundled
Rust crate, NuGet package and npm package; see [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).

**Admin in development.** "Run as admin" relaunches the current executable elevated. In `pnpm tauri dev`
the original process hides and stays alive until the elevated copy exits, so the dev server keeps running.
Hot reload works in the elevated window.

Only one FrameCulprit runs at a time; launching it again focuses the open window. Note that a non-elevated
terminal can't close an elevated FrameCulprit, so close it from its window before rebuilding.

`pnpm dev` alone serves the UI in a browser with mock data, which is handy for design work.

## Tests

```powershell
# Rust: core logic (sensor protocol, PresentMon CSV, frame stats and stutters, game detection, thermal status,
# RAM split, CPU load, footprint, bottleneck rules, stutter causes, app impact and protection, PC check rules,
# SMBIOS and RAM part numbers) and Windows API smoke tests (including closing a test app, reopening one through
# Explorer, and reading this PC's monitors, GPUs and memory modules)
cd src-tauri; cargo test --workspace

# .NET sidecar: sensor mapping, memory inventory, tuning commands
dotnet test sensors

# Frontend: formatting, graph and verdict helpers, settings tips, background app copy, PC check grouping, fan curves,
# and component tests (jsdom) for the Tuning page's apply/keep/revert flow and the game profile's driver cap
pnpm test

# Regenerate TypeScript types from the Rust model (src/bindings/); CI fails if the committed ones are out of date
pnpm bindings

# Lint and formatting, as CI checks them (rustfmt and clippy need `rustup component add rustfmt clippy`)
pnpm lint
cd src-tauri; cargo fmt --all --check; cargo clippy --workspace --all-targets -- -D warnings
```

### Bottleneck fixtures

Each rule has a test that replays a session file from `src-tauri/crates/core/tests/fixtures/engine/`, one
reading per second. The checked-in files are generated by `generate.py` in that folder from typical readings. To
record a real session in the same format, start FrameCulprit with an output file set:

```powershell
$env:FRAMECULPRIT_RECORD = "$PWD\my-session.ndjson"; .\src-tauri\target\release\frameculprit.exe
```

It appends one line per second while a game is detected.

## Measure the footprint

Start the release build, then:

```powershell
scripts\measure-footprint.ps1 -Seconds 60
```

This reports CPU (share of all logical processors) and private working set for FrameCulprit and every process
it started: WebView2 and the sensor sidecar. It reads performance counters, so it also works when FrameCulprit
runs as admin and the terminal doesn't. The footer inside the app shows the same numbers.

## Project layout

```
src/                      React UI
  bindings/               TypeScript types generated from Rust (do not edit)
  features/               Dashboard cards, top bar, settings
  ui/                     Primitives: Card, Tile, Pill, bars, tooltips, animated numbers
  styles/                 Design tokens, fonts, components
src-tauri/
  src/                    App: sidecar supervisor, 1 Hz collector, Tauri commands
  src/win/                Read-only Windows APIs (NtQuerySystemInformation, PDH, registry, elevation)
  crates/core/            Pure logic and the snapshot model, unit-tested
sensors/                  .NET 10 sensor sidecar (LibreHardwareMonitor) and tests
scripts/                  build-sidecars.ps1, measure-footprint.ps1, check-recording.ps1, collect-licenses.ps1
licenses/                 Standard licence texts and upstream notices used by collect-licenses.ps1
src-tauri/windows/        NSIS installer hooks
website/                  Static website, published to Cloudflare Pages (see website/README.md)
docs/DECISIONS.md         Architecture and product decisions
```

## How data flows

1. `frameculprit-sensors.exe` reads LibreHardwareMonitor once per second and writes NDJSON to stdout. It
   exits when its stdin closes, so it can't outlive the app. Tuning commands arrive on its stdin, one JSON object
   per line.
2. When a game is detected, `presentmon.exe --process_id <pid> --output_stdout …` streams one CSV row per frame.
   `frameculprit-core` parses it, keeps a 60-second window and computes FPS, lows, stutters and the cap. New
   frames go to the graph as a `frames` event 4 times a second. All children belong to a job object, so they die
   with FrameCulprit, and PresentMon's ETW session is stopped on exit (and again on the next launch after a crash).
   While a game is detected, an activity sampler records CPU, disk, network and per-app activity every 250 ms.
   Stutters wait about a second for samples from after them, then reach the graph with a cause.
3. The Rust collector reads OS counters every second, merges the latest sensor sample, and builds a
   `Snapshot` in `frameculprit-core`. That's also where it decides why any value is missing.
4. The bottleneck engine adds its verdict to the snapshot, which is emitted to the UI as a `telemetry` event.
   The overlay gets its own copies (`overlay:telemetry`, `overlay:frames`), so a sleeping dashboard is sent
   nothing.
