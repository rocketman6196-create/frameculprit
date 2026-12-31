# Decisions

> **Names.** The app was called FrameSense while it was built, Hitchwise for versions 1.0.0 to 1.0.3, and
> FrameCulprit from 1.1.0 (see the last section). Sections are left as they were written: where an older one says
> Hitchwise, `hitchwise-*`, `Hitchwise.Sensors` or `hitchwise.pages.dev`, today's name is FrameCulprit,
> `frameculprit-*`, `FrameCulprit.Sensors` and `frameculprit.pages.dev`.

Agreed before Phase 1 (2026-10-17). Each entry says what we chose and why.

## Stack

| Area | Choice | Why |
|---|---|---|
| Shell | Tauri 2 (stable 2.12), React 19, TypeScript 6, Vite 8 | Small footprint and a web UI that can match the design exactly. Tauri 3 is still alpha. |
| Sensor sidecar | .NET 10 LTS (not .NET 8) with LibreHardwareMonitorLib 0.9.6 | .NET 8 support ends 2026-11-10. Published self-contained, single-file and trimmed (about 18 MB) so users need no runtime. |
| Kernel driver | **PawnIO** (signed, open source), not WinRing0 | Microsoft flags WinRing0 as a vulnerable driver, and anti-cheats block it. LibreHardwareMonitor 0.9.6 uses PawnIO and ships its signed modules, but the driver itself is installed separately (`winget install namazso.PawnIO`). |
| Frame timing (Phase 2) | PresentMon console app as a sidecar, behind an interface | MIT licence, no service to install. Can be swapped for the PresentMon SDK and service later. |
| OS data | Rust, using `NtQuerySystemInformation` and PDH | One system-wide call gives every process's CPU time and private working set without opening a handle to any process, including the game. |
| Logic | Pure crate `hitchwise-core` | All rules, unit-tested against recorded data. TypeScript types are generated from it with `ts-rs`. |
| Settings | JSON file in the app config folder | Stays JSON (changed in Phase 7): it's small, read at startup and hand-editable. Profiles and session history went to SQLite. |
| Installer | NSIS (Phase 8) | Allows a per-user install; PawnIO can be an optional elevated step. |

## Product decisions

1. **Footprint is measured honestly**: the whole process tree (app, WebView2 processes, sidecars), counted as private working set. Targets: under 1% CPU; about 150 MB while a game runs with the dashboard hidden (WebView suspended, Phase 8) and about 220 MB with the dashboard open.
2. **Game process priority is removed from profiles.** Writing to an anti-cheat-protected process is the kind of action we promised never to take. Power plan switching and lowering the priority of background apps stay.
3. **"Pause sync" becomes "Close until game ends"**, with an automatic relaunch afterwards. Sync clients have no public pause API, and suspending them risks corrupting their syncs.
4. **Admin model**: Hitchwise runs as the user. One click relaunches it elevated (UAC). In Phase 2, a one-time "Add me to Performance Log Users" button will let frame capture run without admin.
5. **Kernel driver can be turned off** in Settings ("Use kernel driver for CPU sensors"). CPU temperature and power disappear, and everything else keeps working. This is the escape hatch if an anti-cheat ever objects.
6. **Stutter matching** (Phase 3) uses a 250 ms process-sample ring buffer. "Shader compile" is only ever labelled *possible*; anything else unmatched is "unknown".
7. **FPS cap and VRR are never guessed.** The cap is detected from frame-time clustering or taken from the profile. VRR comes from NVAPI when it's reliable; otherwise it shows "Unknown".
8. **1% and 0.1% lows** are the 99th and 99.9th percentile frame times, shown as FPS. The live window is a rolling 60 s; session reports use the whole session.
9. **Ping** goes only to a server the user picks from regional endpoints or types in, and is labelled approximate where game servers ignore ICMP.
10. **"Show settings to change"** (Phase 3): hand-written tips for Valorant, CS2 and Apex, generic advice elsewhere.
11. Per-app bandwidth (Phase 5) needs admin (ETW). Without admin the network panel shows total throughput only.

## Phase 1 implementation notes

- **Where each number comes from.**
  - From the OS, in Rust, so it works without the sidecar or admin: CPU load, busiest core, effective clock (`% Processor Performance` × base frequency, the same method as Task Manager), RAM, paging, the CPU name and Hitchwise's own footprint.
  - From LibreHardwareMonitor in the sidecar: temperatures, power, GPU load, VRAM and the RAM inventory (SMBIOS).
- **The RAM split** uses private working sets. Game and Apps are their processes; Windows is everything else in use (system processes, kernel, drivers), so the three always add up to "used".
- **Throttle points.**
  - CPU: measured TjMax when the CPU reports it (Intel, via PawnIO). Otherwise the spec-sheet value: 100 °C for Intel; for AMD, 89 °C on Ryzen 7000 X3D, 90 °C on Ryzen 5000 (G-series 95 °C) and 95 °C on everything else. Typical values show with a "~".
  - GPU: NVIDIA's default GPU Boost target, 83 °C.
  - The tooltip says whether the value is measured or typical.
- **WebView2 runs with background networking, component updates and sync disabled**, which supports the "no network calls" rule, and with V8 lite mode, which lowers memory.
- **The sidecar exits when stdin closes**, so it can't outlive Hitchwise even after a crash. It starts with `DETACHED_PROCESS`, so no `conhost.exe` is created.
- **Single instance**, enforced with a named mutex. A second launch focuses the running window, because two copies would fight over the WebView2 profile and show a blank window. An elevated relaunch (`--relaunched`) waits up to 10 s for the old copy to exit.
- **Elevated runs use a separate WebView2 profile** (`webview-admin`). Files an elevated WebView2 writes can't be reopened by a later non-elevated run.
- **UI rendering cost**: numbers only animate when their displayed text changes, and bar fills use compositor-only `transform`. This cut the WebView's CPU use from about 0.8% to about 0.2%.

## Phase 2 implementation notes

- **PresentMon 2.6.0 console app**, pinned by SHA-256 and checked for Intel's signature at build time. It runs
  with `--process_id` (so it works without admin, given Performance Log Users), `--no_track_input`, and its own
  session name `Hitchwise` so it never collides with a PresentMon the user runs.
- **Frame time is `MsBetweenAppStart`**: the CPU frame time FPS counters report, falling back to
  `MsBetweenPresents` on older versions. Columns are found by header name. The parser is tested against a real
  2.6.0 capture (`crates/core/tests/fixtures`).
- **Average FPS and frame time** cover the last 3 s. **1% and 0.1% lows** are the 99th and 99.9th percentile
  frame times over 60 s (nearest rank), shown as FPS. The 1% low needs 100 frames and the 0.1% low 1000. The
  0.1% low turns warn-colored below half the average.
- **Stutter**: a frame of at least 2.5× the median of the previous 120 frames and at least 4 ms longer (so
  1.5 → 4 ms at 600 FPS doesn't count). Spikes within 100 ms merge into one. Causes stay empty until Phase 3;
  the UI never guesses one.
- **Cap detection**: over the last 5 s, at least 90% of frames within ±5% of the median while the GPU is busy
  less than 80% of each frame. A steadily GPU-bound game is just as consistent, but its GPU is busy for nearly
  the whole frame. **VRR** shows "—": it can't be read reliably yet.
- **Present mode** is reported as exclusive fullscreen, direct (independent) flip, or composed. Phase 6 uses
  it to warn that the overlay can't show over exclusive fullscreen.
- **Heuristic detection** needs 5 consecutive seconds of a monitor-covering foreground window with the primary
  GPU at 60% or more, and excludes browsers, players, launchers and editors. A user list entry wins over the
  built-in list.
- **"Allow without admin"** adds the account to Performance Log Users (well-known SID S-1-5-32-559, so it works
  on any Windows language) through one elevated PowerShell call. It takes effect after the next sign-in, and the
  UI says so.
- **Settings files with a UTF-8 BOM** (Notepad, PowerShell 5) are accepted; before this fix they silently
  reset to defaults.

## Phase 3 implementation notes

- **The engine works on once-a-second readings** in a rolling 10-second window. It gives its first verdict after
  5 seconds of play; minimised or loading seconds don't count. Rules and thresholds are in the README.
- **Confidence** comes from how consistently the rule held (9-10 of 10 seconds: high; 7-8: medium; 6: low). It
  drops a level when PresentMon's per-frame GPU or CPU busy time disagrees, or when frame timing is off.
- **CPU-bound uses PresentMon as a second signal.** Per-core load sampled once a second can miss a game thread
  that hops between cores, so "a thread near 100%" also counts when the game's CPU work fills 90%+ of each frame
  while the GPU waits. Per-core evidence alone caps confidence at medium.
- **Throttling** compares clocks with the best 10-second median seen under sustained load this session, and the
  "performance lost" figure is that clock drop. A drop with normal temperatures is reported as "clocks dropping",
  probably a power limit, not as thermal throttling. GPU throttle points are typical values (NVIDIA's 83 °C target),
  so GPU thermal verdicts top out at medium confidence.
- **Hysteresis**: a different verdict has to win 3 ticks in a row before it replaces the shown one.
- **Stutter causes** use a 4 Hz activity sampler that runs only while a game is detected: one
  `NtQuerySystemInformation` call (CPU time and I/O for every process, no handles), per-core times, the
  `PhysicalDisk(_Total)\Disk Bytes/sec` counter, and physical network adapter totals (`GetIfTable2`, local
  counters, no traffic). Each stutter is matched against the samples within ±500 ms and a 4-second baseline
  before them. Thresholds:
  - a background app reaching 25% of a core and 3× its usual + 10 points, or starting and using 10%+;
  - total CPU up 15 points;
  - disk at 15+ MB/s and 4× usual;
  - network at 20+ Mbps and 4× usual;
  - the game's own CPU up half a core or 30% ("possible shader compile", never stated as certain).

  The largest burst relative to its threshold wins. Stutters without samples around them (the sampler wasn't
  running yet) get no cause rather than "unknown".
- **Frames and samples share one clock.** PresentMon runs with `--qpc_time_ms`, so each frame carries its CPU
  start on the performance-counter clock, which Hitchwise also uses. In PresentMon 2.6.0 that switches the time
  column to `TimeInSeconds` and adds `CPUStartQPCTimeInMs`; the parser handles both, and newer names. If the
  column is ever missing, the offset is estimated from when frames arrive.
- **Stutter marks reach the graph about a second late**, once samples after them exist, so their chips appear
  with the cause already filled in instead of changing afterwards.
- **"Show settings to change"** has hand-written tips for VALORANT, CS2 and Apex (GPU-bound, CPU-bound, VRAM) and
  generic tips otherwise. CPU-bound tips include the cap the engine suggests, in each game's own form (Limit FPS
  Always, `fps_max`, `+fps_max`).
- **Fixtures**: one NDJSON file per rule in `crates/core/tests/fixtures/engine`, in the same format Hitchwise
  records with `HITCHWISE_RECORD`. The checked-in ones are generated from typical readings by `generate.py`;
  real recordings can be added alongside.

## Phase 4 implementation notes

- **Apps are grouped by process name**, so a browser's forty processes are one row. CPU is a share of the whole
  machine (Task Manager's scale) and GPU is the busiest engine per process (Task Manager's method, from the
  "GPU Engine" counters, readable without admin). Both are averaged over 10 seconds so rows don't jump around.
  RAM is private working set, matching the RAM card's "Apps" segment.
- **Impact thresholds** (medium / high): CPU 2% / 6% of the machine, GPU 3% / 10%, RAM 500 MB / 2 GB. The
  resource the game is short of (from the verdict) counts at half: CPU when CPU-bound, GPU when GPU-bound or VRAM
  is full, RAM (300 MB / 1 GB) under RAM pressure. Apps under 0.1% CPU, 0.5% GPU and 100 MB are left out.
- **Protection**, checked again in the backend for every request, not only in the UI:
  - anti-cheat (Vanguard tray, EAC, BattlEye, FACEIT, EA anti-cheat): always;
  - launchers: the game's parent chain, plus every known launcher while a game runs;
  - the user's list: starts with Discord, antivirus and audio software (Realtek, Nahimic, Waves, Dolby, NVIDIA
    Broadcast, Voicemeeter, SteelSeries Sonar and others).
- **Closing uses the Restart Manager** with the process ID and creation time, so a reused PID is never hit. It
  sends the sign-out messages, which tray apps with hidden windows handle too (tested). Force close terminates the
  processes, also checked against the creation time, and is only offered when it could help: not when Windows
  refused because the app runs as admin.
- **"Close until game ends"** records the main process's path and arguments before closing (opening only that
  process, with the least access Windows has), and reopens it through Explorer's `IShellDispatch2::ShellExecute`.
  That's the documented way for an elevated process to start an unelevated one. Reopening happens when the game
  exits, when Hitchwise exits, and at the next start if Hitchwise crashed. A failed reopen is retried every
  minute. A sync app that had to be force-closed during a game is reopened too.
- **App names** come from each executable's "File description" ("Google Chrome"), read once per app. Anti-cheat
  processes are never opened, not even to read their name.
- **The dialog** renders at the document root, focuses Cancel first and keeps focus where the user put it while
  the dashboard updates.

## Phase 5 implementation notes

- **Ping presets are AWS DynamoDB regional endpoints.** They answer ICMP (checked on 2026-10-17 for every listed
  region; Bahrain didn't and is left out), and AWS regions are where many game servers run. Google and
  Cloudflare DNS answer from the nearest site. A custom host is checked (letters, digits, `.`, `-` and `:` only)
  in the backend before anything is sent.
- **Ping** uses `IcmpSendEcho` (no admin) once a second with a 1-second timeout. Ping is the average of the last
  10 replies, jitter the mean change between consecutive replies over 30 probes, and loss the share of the last
  60 probes without a reply. The address is looked up again every 10 minutes. IPv6-only servers say they aren't
  supported yet.
- **Per-app bandwidth** uses a real-time ETW session (`Hitchwise-Net`) on Microsoft-Windows-Kernel-Network with
  the IPv4 and IPv6 keywords, counting TCP and UDP send and receive events (IDs 10/11, 26/27, 42/43, 58/59) by
  the process ID in each event. The session is stopped on exit and cleared at the next start after a crash.
  It starts whenever permission allows, and a failed start is retried every minute.
- **Hogs**: 8 Mbps in either direction, averaged over 5 s, from any app except the game and Hitchwise. Windows'
  own services count, since Windows Update and Delivery Optimization are typical culprits. Competitive games use
  well under 1 Mbps, so without per-app data a total over 8 Mbps is flagged as "Something".
- **Closing a hog** goes through the same backend checks and dialog as the apps table (shared `useAppCloser`).

## Phase 6 implementation notes

- **The overlay is a second Tauri window** loading its own small page (`overlay.html`), so none of the
  dashboard's code runs in it. It's created when a game is detected and destroyed when the game ends.
  Measured: about 17 MB (its WebView2 renderer) and no measurable CPU.
- **It never takes focus.** Tauri's `transparent(true)` turns focus back on, so the builder sets
  `focused(false)` and `focusable(false)` after it. The window also gets `WS_EX_NOACTIVATE` and
  `WS_EX_TOOLWINDOW`, is shown with `SW_SHOWNOACTIVATE`, and ignores the mouse (`WS_EX_TRANSPARENT`). Checked
  live: the foreground window stayed on the test game.
- **Placement** is on the monitor the game was last seen on, 16 px from the chosen corner, at that monitor's
  DPI. The page reports its own height, so the window always fits its content.
- **Exclusive fullscreen** (from PresentMon's present mode) hides the overlay and shows a note on the Frames
  card. Without frame-capture permission the present mode is unknown, so the overlay is shown and may simply be
  invisible over an exclusive-fullscreen game.
- **Hotkey** via `RegisterHotKey` on its own message-loop thread. When another app holds the combination,
  Settings says so. With a game running it switches between the overlay and the full panel (minimising the panel
  hands focus back to the game); without a game it shows or minimises the panel.
- **Closing the dashboard quits Hitchwise**, even while the overlay window exists.
- **Every WebView shares the same browser arguments and profile** (`webview_options`), which WebView2 requires.
- **Thread safety**: the overlay's resize command is async, so it never runs on the main thread, which the
  overlay manager may be waiting on while it creates the window.

## Phase 7 implementation notes

- **SQLite via `rusqlite` (bundled)** in the core crate, so the store is tested against an in-memory database.
  `hitchwise.db` lives in the local app data folder, in WAL mode so saving a report never blocks the UI reading
  history. Reports and profiles are stored as JSON in their rows, so adding a field needs no migration;
  `user_version` is there for when one is needed.
- **Whole-session lows** come from a log-scale histogram of frame times (1% wide buckets from 0.25 ms to 14 s,
  about 4 KB). The average is exact; the 1% and 0.1% lows are within 1% of exact (tested against 100,000
  frames). It's filled by the capture thread, which sees every frame, and survives PresentMon restarts within a
  session.
- **Sessions shorter than 60 s aren't saved.** The comparison calls changes under 3% (or 2 °C) unchanged, and
  says "new" rather than a percentage when stutters go from zero to some.
- **Profiles apply without a prompt at game start.** A dialog there would steal focus from the game, so consent is
  given once, when the profile is saved; the editor says exactly what will happen. Protected apps are still never
  closed. What was done shows on a strip under the top bar.
- **Undo is crash-safe.** The previous power plan and each lowered process's priority class (with its creation
  time) are written to `revert-after-game.json` before anything changes. They're restored at game end, at
  Hitchwise exit, and at the next start if a crash got in the way. Priority is only ever lowered, never raised:
  an app already at idle is left alone.
- **The profile's FPS cap** feeds the bottleneck engine when no cap is detected (decision 7). The reminder appears
  when the detected cap differs by more than 3%, or when there's no cap and FPS runs more than 5% over the planned
  one.
- **Live test**: a profile closed a test app through the Restart Manager, lowered another to below normal and
  switched to High performance. After 75 s the report was saved and the plan and priority were back.

## Drives card (added on request after Phase 7)

- **Windows APIs, not LibreHardwareMonitor.** Without admin, LibreHardwareMonitor 0.9.6 enumerates no drives at
  all. Windows answers every query we need on a handle opened with no access rights, so no admin is needed:
  `IOCTL_STORAGE_QUERY_PROPERTY` gives the model and bus (`StorageDeviceProperty`), SSD or hard drive
  (`StorageDeviceSeekPenaltyProperty`) and temperature with the drive's own limits
  (`StorageDeviceTemperatureProperty`); `IOCTL_STORAGE_GET_DEVICE_NUMBER` maps drive letters to disks.
  On the test PC this found 4 drives and temperatures for 3 of them (an older WD hard drive reports none).
- **Speeds** come from the `PhysicalDisk(*)` counters (read and write bytes per second, and busy time as
  100 − % idle), keyed by the disk number at the start of each counter instance ("2 C:").
- **Hot points** are defaults per type (NVMe 70 °C, SATA SSD 65 °C, hard drive 55 °C), tightened by the drive's
  own warning limit only when that's lower. Some firmware reports 100 °C, which is too late to be useful.
- **Sleeping hard drives are left asleep.** A temperature query can spin one up, so a hard drive is only queried
  while it has done I/O in the last minute; the counters that show this don't wake it.
- **Refresh**: speeds every second, SSD temperatures every 2 s, the drive list and free space every 30 s.

## Phase 8 implementation notes

- **The dashboard sleeps while it's minimised or hidden.** Its WebView2 controller is set invisible, the page is
  suspended (`TrySuspend`, like a sleeping browser tab) and its memory target is set to low. The collector stops
  sending it events; the overlay has its own event names (`overlay:telemetry`, `overlay:frames`) so it keeps
  updating. Tauri delivers an event to every WebView with a listener for that name, whatever the target, so
  separate names were the only way to leave the dashboard alone. Restoring the window (any resize or focus
  event) wakes it before it's drawn and sends the latest snapshot at once. The frame-time graph has a gap for the
  time it slept. Each payload is serialized once for both views.
- **Measured** (release build, no admin, 60 s): dashboard open 0.53% CPU / 124 MB; minimised 0.22% / 51 MB;
  with a game and the overlay, dashboard minimised, 0.24% / 112 MB. The dashboard renderer drops from about
  30 MB to under 6 MB while asleep. Restored, it's drawn with fresh numbers within 400 ms.
- **Installer: NSIS, per user** (`%LOCALAPPDATA%\Hitchwise`, no admin), from Tauri's template plus
  `src-tauri/windows/installer-hooks.nsh`. On a first interactive install without PawnIO it offers
  `winget install namazso.PawnIO` (silent, updates and passive installs never ask). PawnIO isn't bundled, so
  Hitchwise never ships or pins a kernel driver itself. WebView2 uses Tauri's download bootstrapper, which only
  runs when the runtime is missing (it's built into Windows 11). Not code-signed yet.
- **Licences**: `scripts/collect-licenses.ps1` writes `THIRD-PARTY-LICENSES.txt` into the install folder from
  the licence files of every Rust crate compiled in (normal dependencies for x86_64-pc-windows-msvc), the
  sidecar's NuGet packages, the .NET runtime's notices, PresentMon, LibreHardwareMonitor's notices and the
  bundled npm packages. Packages that ship no licence file get the standard SPDX text from `licenses/`. Identical
  texts are listed once with every package that uses them (257 packages, 158 texts).
- **Start with Windows** is a value in the user's Run key (`"…\hitchwise.exe" --autostart`), off by default.
  The sign-in launch creates the dashboard hidden and shows it minimised without activating it, so it starts
  asleep and never takes focus. Release builds rewrite the entry's path at every start (so a reinstall elsewhere
  keeps working) but leave a Task Manager "Disabled" alone; turning the setting on in Hitchwise clears it.
  Debug builds never touch the entry. The uninstaller removes both values.
- **No elevated auto-start.** The usual way is a scheduled task with highest privileges. But the per-user install
  folder is writable without admin, so such a task would let any program the user runs swap the executable and
  get admin rights at the next sign-in. CPU temperature after an auto-start therefore still needs "Restart as
  admin".
- **Fix**: a second launch focused the first window titled "Hitchwise", and Windows compares titles without case,
  so an Explorer window open on a "Hitchwise" folder could be focused instead. It now also matches Tauri's window
  class.

## Phase 9 implementation notes

- **The PC check reads, never writes.** Changing a monitor's refresh rate, a BIOS option or a Windows setting from
  Hitchwise would be easy to get wrong and hard to undo, so each check says what to change and, where Windows has
  a Settings page for it, opens that page. The pages are a fixed list of `ms-settings:` addresses the backend picks
  from an enum, opened through Explorer so they open as the user even when Hitchwise is elevated.
- **Where each fact comes from**, all without admin:
  - monitors: `QueryDisplayConfig` (name, exact refresh rate, which adapter) and `EnumDisplaySettingsW` (the
    fastest non-interlaced rate at the current resolution). Virtual displays (Parsec, remote desktop) are skipped;
  - GPUs: Configuration Manager on the display device class: description, PCIe current and maximum link width
    (`DEVPKEY_PciDevice_*LinkWidth`), driver version and date. Link *speed* isn't checked: cards drop to PCIe 1.1
    at idle to save power, so it would look wrong whenever the PC is idle;
  - memory: the raw SMBIOS table (`GetSystemFirmwareTable('RSMB')`, type 17), parsed in the core crate;
  - Game Mode, Game Bar, mouse, HAGS, windowed optimisations and the power mode: registry values; the power plan
    and battery from the power APIs; free space from the volume list the Drives card uses.
- **Integrated or graphics card** goes by vendor and name, because Windows only exposes the difference through a
  Direct3D device, which would load the graphics driver into Hitchwise: NVIDIA only makes cards, AMD's built-in
  GPUs are named "... Graphics", Intel's cards are "Arc A..." and "Arc B...". Monitor-port checks only run on
  desktops (no battery): on a laptop the built-in screen is wired to the processor's graphics on purpose.
- **RAM rating.** SMBIOS's "maximum speed" is usually the standard (JEDEC) speed, not the XMP/EXPO one, so a kit
  only counts as "below its rating" when its part number (Corsair, G.Skill, TeamGroup, ADATA, Kingston FURY and
  Crucial patterns, tested) or its own maximum is higher than what it runs at. A kit at exactly the standard speed
  with no readable rating gets a "worth trying" that says how to check the box or sticker.
- **Channels** come from the SMBIOS slot names. Intel's DDR5 boards name both modules "ChannelA" on different
  controllers, so the controller is part of the channel; "all modules on one channel" is only said when every
  module's slot name gives one.
- **Not checked**: Resizable BAR (no public API short of each vendor's SDK), VRR/G-SYNC (decision 7), Memory
  Integrity (turning off a security feature isn't something Hitchwise should suggest) and BIOS version.
- **Cost**: about 42 ms on the test PC, once at start and on each open. Measured footprint (release, no admin,
  60 s): dashboard open 0.48% CPU / 122 MB, minimised 0.17% / 39 MB, the same as Phase 8.
- **Installer tested live** (left over from Phase 8): a silent per-user install in 2 s, an upgrade install over
  it, the Start menu and uninstall entries, "Start with Windows" on/off/on writing the installed path, the sign-in
  launch (minimised and asleep), and a silent uninstall that removes the files, Start menu folder, startup entry
  and uninstall entry while keeping settings and history.
- **Fix**: the sign-in launch took keyboard focus. The window builder focuses a new window by default, even a
  hidden one, so about a quarter of a second after sign-in Hitchwise became the foreground window and could take
  keystrokes meant for whatever the user had opened. The dashboard is now created unfocused when it starts
  minimised; a 30-second watch confirmed it stays minimised and never becomes the foreground window.

## Phase 10 implementation notes (v1.0.0, release plumbing)

- **Distribution.** The source repository stays private. Installers, `latest.json` and release notes go to a public
  repository, `rocketman6196-create/hitchwise` (GitHub Releases: free, no bandwidth limit, and the
  updater can read it). The website (Phase 12) links there.
- **One version** in `package.json`, `src-tauri/Cargo.toml` and `src-tauri/tauri.conf.json`;
  `scripts/check-version.ps1` (`pnpm check-version`) fails when they differ, or when a release tag doesn't match.
- **Updates** use `tauri-plugin-updater`. The public key is in `tauri.conf.json`; the private key and its password
  were generated with `tauri signer generate` and live outside the repository (`%USERPROFILE%\.tauri\`), to be
  stored as GitHub secrets in Phase 11. Losing the private key means existing installs can never update again, so
  it needs an offline backup.
  - The check runs in Rust; the WebView still has background networking disabled and the CSP is unchanged.
  - Status travels in the snapshot (`Snapshot.update`), not in a separate event, so a sleeping dashboard catches up
    when it wakes like everything else.
  - Downloads happen in the background; installing only on a click, refused while a game is detected
    (`update::install_blocked`). On Windows the plugin exits with `process::exit`, which skips Tauri's exit event,
    so its `on_before_exit` hook runs the same `shutdown` as quitting (save the session, undo the profile, reopen
    sync apps, stop the ETW session).
  - `bundle.createUpdaterArtifacts` stays off in `tauri.conf.json`, so a local `pnpm tauri build` doesn't need the
    private key. The release workflow turns it on.
  - The installer hooks already skip the PawnIO offer for `/UPDATE` and passive installs.
- **The privacy promise changes** from "no network calls except the ping you choose" to "no telemetry; network only
  for the ping you choose and a daily update check you can turn off". The README says what is fetched.
- **Logs** (`tauri-plugin-log`): info level in release, debug in development; tao, wry, reqwest, hyper and rustls
  limited to warnings. **Crash files**: release builds abort on panic, so a panic hook writes the file before the
  default hook runs. The release binary is stripped, so the backtrace has addresses rather than names; the message
  and location are what matter. File names carry a sortable UTC time (`diagnostics::file_timestamp`).
- **Links** the app opens are a fixed list (`links::Link`); the UI can't pass a URL. They open through Explorer
  (`shell_launch`), so even an elevated Hitchwise opens the browser as the user.

## Phase 11 implementation notes (CI and releases)

- **CI** (`ci.yml`, `windows-latest`): version check, typecheck, frontend tests, sidecar tests, core tests, and
  `cargo test -p hitchwise --no-run`. The app crate's own tests are Windows smoke tests that need a desktop
  session (Explorer's shell window, monitors, a GPU, PowerShell launched through Explorer). Hosted runners have
  none of those, so CI only compiles them and they stay a local step.
- **Releases are scripted, not `tauri-action`.** `scripts/make-release.ps1` turns a signed build into the upload
  (installer, `.sig`, `latest.json`, a stable-named `Hitchwise-setup.exe`, notes from `CHANGELOG.md` with the
  SHA-256) and runs `gh release create` on the public repository. The same script runs locally with `-DryRun`, so
  the release steps can be checked without CI, and there's one fewer third-party action holding the signing key.
- **Updater artifacts only in release builds**: `src-tauri/tauri.release.conf.json` turns on
  `bundle.createUpdaterArtifacts`, merged in with `tauri build --config`.
- **`latest.json`** lists both `windows-x86_64` and `windows-x86_64-nsis` with the same installer and signature, and
  is written as UTF-8 without a byte-order mark.
- **Pre-release versions** (`-beta.1`) are GitHub pre-releases, which `releases/latest/` skips, so the updater never
  offers them.
- **Token scope**: a fine-grained token with Contents read/write on the releases repository only; the workflow's
  own `GITHUB_TOKEN` stays read-only.
- **Files for the public repository** (README with download, SmartScreen and privacy, and an issue form that asks for
  Copy diagnostics) live in `docs/releases-repo/` and are copied there by hand once.
- `packageManager` in `package.json` pins pnpm for CI.

## Phase 12 implementation notes (website)

- **Plain static files, no build step** (the plan said Vite + React). The site has two dynamic bits, the download
  button's version and the changelog, and neither needs a framework. With no build, Cloudflare Pages serves
  `website/` as it is: nothing to install, no lockfile or pnpm version for Cloudflare's build image to get wrong,
  and the whole site (HTML, CSS, JS, fonts, seven screenshots) is about 0.6 MB.
- **Hosted on Cloudflare Pages**, not Vercel: the user chose it. (On 2026-12-08 the site moved to GitHub Pages and,
  later the same day, back to Cloudflare Pages; see the last two sections.)
- **Looks like the app**: `scripts/sync-website.ps1` copies `tokens.css`, the same font files (with their OFL
  licence) and the icon. Dark only, like the app.
- **Downloads** go through `/download`, a Cloudflare redirect to `releases/latest/download/Hitchwise-setup.exe`.
  The page asks GitHub's API for the latest release to show the version and size (cached per browser session;
  GitHub allows 60 requests an hour per IP). While nothing is published the buttons say "First release coming soon"
  and link to the releases page, so nobody gets a 404 download.
- **Changelog** reads GitHub Releases in the browser and renders their Markdown with a small renderer that escapes
  everything first (headings, lists, bold, italics, code, https links, rules).
- **Privacy**: no cookies, analytics or third-party assets. A strict CSP in `_headers` (`script-src 'self'`,
  `style-src 'self'`, `connect-src` only GitHub's API), so no inline scripts or style attributes anywhere.
- **Comparison table** is "Hitchwise vs typical FPS overlays" rather than named products: claims about other
  products' features go stale and could be wrong. Upcoming features are marked "Coming".
- **Screenshots** come from the mock UI with `?admin` (new mock switch, so there's no admin banner), captured by
  headless Edge at 1440 px and 2x density, cropped and saved as WebP with Pillow.

## Phase 13 implementation notes (benchmarks, A/B, change tracking, share)

- **Benchmarks live in the sessions table** with a new `kind` column (schema version 2, added with `ALTER TABLE`;
  existing rows become sessions). A run is compared with the previous run of the same game *and kind*, so a
  60-second benchmark is never measured against a two-hour session. New report fields (`kind`, `label`, `env`,
  `framePcts`, `files`) default when an older row is read.
- **Frames for a benchmark** are recorded in the capture thread alongside the session histogram: a histogram for the
  report and every frame for the CSV, capped at a million rows (about 30 minutes at 550 FPS; the histogram keeps
  counting). Runs stop at their length, on the hotkey, when the game exits (before the capture moves on), or at 30
  minutes. Runs under 5 s or 100 frames aren't saved. Files and the database write happen off the collector thread.
- **A second `RegisterHotKey` listener** (its own thread) for the benchmark hotkey. Settings never let the two
  hotkeys be the same combination; Alt+B is the default (Alt+Shift+B if the overlay already uses Alt+B).
- **Percentiles for A/B**: 16 frame-time percentiles from 1% to 99.9% are stored with each report (64 bytes), read
  from the same 1%-wide histogram buckets as the lows. The chart's x axis is `-log10(1 - p)` so 90-99.9% gets most of
  the width, where runs differ.
- **Game version without touching the game**: `NtQuerySystemInformation(SystemProcessIdInformation)` returns the
  image path of any PID without a handle; the NT device path is mapped to a drive letter with `QueryDosDevice`, and
  the version is the fixed file version of the file on disk. This keeps decision 2 (never open the game's process).
  Driver version comes from the device tree (the GPU whose name matches the sensors'), Windows from the registry, as
  in Copy diagnostics.
- **CSV**: plain comma-separated, header row, empty cells for missing values, times from 0. File names are
  `<game> <UTC timestamp> <frames|sensors>.csv`, with characters Windows forbids replaced. Saved under the Documents
  *known folder*, so a OneDrive-redirected Documents works (it does on the test PC).
- **Share image** is drawn on a canvas in the WebView (no image library): 1200x630, app fonts and accent, the app
  icon from an inline SVG. Copy uses the clipboard API; Save sends the PNG bytes to Rust, which checks the PNG
  signature and writes to `Pictures\Hitchwise`. Explorer opens with the file selected. Revealing a report's CSV
  takes the report id and an index, never a path from the UI.
- **Measured** (release, no admin, dashboard open, no game, 60 s): 0.57% CPU, 137 MB, up from 0.53% / 124 MB. A
  live run with a stand-in game (a PowerShell window on "Your games"): the Alt+B hotkey fired over it, the strip
  explained that frame timing needed permission, and the 80-second session saved its run environment (driver, Windows
  build, the executable's version found without opening the process) and an 80-row sensors CSV in the
  OneDrive-redirected Documents. A full benchmark with frame timing needs admin or a real game and wasn't run here.

## Phase 14 implementation notes (alerts, FPS cap)

- **Alerts reuse the bottleneck verdicts** (throttling, VRAM full, RAM pressure already need several seconds of
  agreement) and add three threshold checks held for 5 s: CPU temperature (default 5 °C under the throttle point),
  GPU temperature (default its throttle point), ping or loss. A 5-minute cooldown per kind; only while a game is
  detected. Text is made in Rust in the user's temperature unit, so the overlay and the Windows notification say the
  same thing. Thresholds are whole degrees, so the settings stay comparable (`Eq`).
- **Notifications** use `tauri-plugin-notification`, off by default: Windows suppresses them during fullscreen play,
  so the overlay is the real alert.
- **FPS cap: NVIDIA only, per game, written once.** NVAPI's driver settings (DRS) store per-application profiles,
  so the cap is set when the profile is saved and the driver enforces it from then on. That replaces the plan's
  "apply at game start, undo at the end": nothing changes at game start, and nothing is left behind by a crash.
  Function IDs, struct layouts (`NVDRS_SETTING_V1` is pack(4), 12,320 bytes) and `FRL_FPS_ID` (0x10835002) come from
  NVIDIA's public NVAPI headers; tests check the sizes. Hitchwise only deletes profiles it created
  (`Hitchwise: <exe>`, not predefined).
- **Admin**: on driver 580.88 a standard user can save DRS changes (tested: set 141, read 141, removed, profile gone).
  For drivers that answer `NVAPI_INVALID_USER_PRIVILEGE`, Hitchwise starts itself elevated and hidden with
  `--nv-fps-cap`, before any window or instance check, and reads the exit code. That path is in place but couldn't
  be exercised on a driver that refuses.
- **AMD and Intel are not automated.** AMD's FRTC through ADLX is global, not per game, and neither ADLX nor Intel's
  IGCL could be tested on this PC (RTX 3060). Blind driver calls risk crashes, so the profile editor names the
  setting in each vendor's software instead. Revisit with test hardware (Phase 18).
- **Live test** (release, no admin): the stand-in game plus a ping to São Paulo fired "Ping 347 ms" after the 5 s
  hold, and "RAM running out" because Windows really was paging at the time. The helper entry point set and removed
  a cap on a dummy executable with exit code 0, and refused a path as the game name. Footprint, elevated copy at
  steady state with the dashboard asleep: 0.22% CPU, 70 MB.

## Phase 15 implementation notes (Xbox Game Bar widget)

- **A separate UWP app** in `gamebar-widget/` (C#, classic UWP, .NET Native in Release), because Game Bar widgets
  must be UWP. It follows Microsoft's MIT sample for activation and the manifest's proxy-stub list. Visual Studio's
  UWP workload was added to the test PC for this.
- **Data link: a file in the widget's LocalState**, not shared memory. A UWP app can't open a named object a
  desktop app creates in the normal session namespace; it would have to live in the app container's namespace with an
  ACL for its SID, which is fragile and hard to get right without the package installed. Every packaged app can
  read its own LocalState, and a desktop app can write there. So the widget needs **no capabilities at all**, and
  Hitchwise writes about 220 bytes a second only while a game runs and the widget is installed (every 5 s
  otherwise), by renaming a temporary file over the old one. The widget polls every 500 ms and calls a feed older
  than 6 s "not running". Values are pre-formatted in Rust (`widget::WidgetFeed`), so the widget only shows text.
- **Finding the widget**: Hitchwise looks in `%LOCALAPPDATA%\Packages` for a family name whose package part is
  `Hitchwise.GameBarWidget` (local builds) or ends in `.HitchwiseGameBarWidget` (the Store name), rescanning every
  30 s. `OverlayStatus.widgetInstalled` lets the Frames card say "press Win+G" or "get the widget".
- **Distribution: Microsoft Store only.** Windows installs MSIX only when it's signed by a trusted certificate (or
  registered unpacked in Developer Mode), and the Game Bar SDK's licence asks for end-user terms the Store's standard
  licence provides. The Store upload (`.msixupload`, x64 + ARM64 bundle) builds; the Partner Center account and
  submission are the user's.
- **Live test**: registered the Debug build unpacked (Developer Mode), ran the release Hitchwise with the stand-in
  game. Hitchwise found the widget's folder and wrote the feed, and the widget in Game Bar showed the live numbers
  (confirmed by the user). Not in CI: hosted runners would need the UWP workload, and the widget changes rarely.

## Phase 18 implementation notes (beta hardening)

- **Scope**: the test matrix needs hardware and people the test PC doesn't have (AMD and Intel cards, a hybrid
  laptop, Windows 10, non-English Windows, anti-cheat games). This phase audits the code for what those would hit,
  fixes it, and builds what testers use: [BETA-TESTING.md](BETA-TESTING.md) with the matrix and anti-cheat table,
  two issue forms in the releases repo (`beta_report.yml`, `anti_cheat.yml`), a "Tested with" table on the website
  (all "Testing now" until reports arrive), and announcement drafts in `announce/`. Filling the tables is the user's
  part, with testers.
- **Bug fixed: clips failed on Windows 10 and Windows 11 before 24H2.** Capture asked for a minimum update interval
  (`GraphicsCaptureSession.MinUpdateInterval`, Windows 11 24H2+); `windows-capture` refuses to start when an option
  isn't supported, and both attempts (with and without the border) asked for it. Every option (border, cursor,
  interval) is now requested only when `ApiInformation` says the property exists. Hitchwise already throttles to
  60 FPS, so the interval was only an optimisation.
- **Bug fixed: integrated graphics could be taken for the GPU.** `primary_gpu` took the first NVIDIA or AMD entry,
  and LibreHardwareMonitor lists AMD before NVIDIA, so a Ryzen 7000+ desktop (integrated Radeon on by default) or a
  Ryzen laptop with an RTX card showed the iGPU in the GPU card, game detection's GPU load and fan curves. Now ranked:
  NVIDIA, then Radeon cards ("RX", "PRO", "VII", "FURY" in the name) and Intel Arc cards (A/B/C + digits, e.g.
  "Arc B580"), then integrated Radeon, then other integrated graphics; first of equals wins.
- **Checked, no change needed**: performance counters are added with `PdhAddEnglishCounterW` (localized Windows),
  the sidecar uses invariant culture, Performance Log Users is found by SID, no Windows-11-only calls outside clips,
  the installer downloads WebView2 when missing, Ryzen CPU temperatures have Tctl/Tdie fallbacks.
- **Diagnostics list what works**: one line with the Windows Graphics Capture options the PC supports, and (with
  tuning on) the card's power range, whether clock offsets work, and how many fans of each kind were found.
- **Betas are pre-releases** (`v1.0.0-beta.1`): the updater never offers them, so testers install each by hand.

## Phase 17 implementation notes (fan curves and GPU tuning)

- **The sensor sidecar does every write; the app decides.** The curve engine, the 15 s countdown, crash and driver
  reset handling and the "proven" rule are pure Rust in `core::tuning` (unit-tested). Once a second the app sends the
  sidecar the whole wanted state (`apply`: the card's values with a `seq`, and a target per fan); that message is
  also the heartbeat. The sidecar (`Tuner.cs`) writes only what changed.
- **Why the sidecar, not the app**: it's the process that can put things back after Hitchwise dies. When tuning is
  on it is left out of the kill-on-close job, so a crash closes its stdin instead of killing it, and it resets
  everything it touched before exiting. Restarts close stdin first and kill only after 3 s. A 10 s watchdog covers a
  hung app. Only a hard kill of the sidecar itself (or a power cut) skips the reset; NVML values then last until the
  driver reloads or the PC restarts, and motherboard headers until the next boot.
- **Active only while Hitchwise runs** (unlike MSI Afterburner, which leaves an overclock applied). Simpler and
  safer: nothing outlives the app, and fan curves need it running anyway.
- **Admin only.** NVML and the motherboard fan controller refuse writes otherwise (`NVML_ERROR_NO_PERMISSION`). A
  one-off elevated helper (as for the driver FPS cap) can't work here: the countdown's revert would need a second UAC
  prompt, and if nobody answered it the change would stay. Without admin the drawer is read-only with "Restart as
  admin".
- **NVIDIA through NVML**, NVIDIA's documented API in `nvml.dll`: `nvmlDeviceSetPowerManagementLimit`,
  `nvmlDeviceSetClockOffsets` (P0, driver 555+; the older `...VfOffset` functions return NOT_SUPPORTED on the test
  PC), `nvmlDeviceSetFanSpeed_v2` / `nvmlDeviceSetDefaultFanSpeed_v2`. LibreHardwareMonitor's NVIDIA fan control
  uses private NVAPI calls, so NVIDIA cards' fan controls from it are skipped. On the test PC (RTX 3060, driver
  580.88) without admin: power limit 100-170 W (default 170), core offset -1000..+1000, memory -2000..+6000, 2 fans at
  30-100%, and every write returns NO_PERMISSION.
- **Hitchwise's own offset limits** (-500..+300 core, -1000..+2000 memory) inside the card's: the card allows far
  more than any card survives, and these cover what people actually run.
- **Other fans through LibreHardwareMonitor controls** (`ISensor.Control`: `SetSoftware`, `SetDefault`). The
  motherboard group is enabled only when tuning is on and PawnIO is usable (it's how SuperIO chips are reached). A
  header's speed sensor is matched to its control by index. USB fan controllers (`IsControllerEnabled`) are left
  off: they open HID devices that vendor apps (NZXT CAM, iCUE) also use.
- **AMD and Intel clock/power tuning deferred** to the Phase 18 test matrix. ADLX is a C++ interface tree and IGCL
  similar; writing GPU-tuning code that has never run on the hardware isn't acceptable for something that can crash
  a PC. The drawer points to AMD Software / Intel Graphics Software. AMD cards' fans still work through
  LibreHardwareMonitor's ADL support.
- **Driver reset detection**: after a write the sidecar records what the driver reports and compares every second.
  Back at stock without being asked (or NVML's GPU_IS_LOST) means the driver reset; the sidecar forgets the values,
  and since it only writes a new `seq`, the app's next heartbeat can't put the crashing values back. Changed to
  something else means another app (Afterburner) took over: Hitchwise stops tuning the card and says so. A driver
  reset also hands the fans back to the driver; the sidecar notices the policy change and sets them again.
- **Crash marker**: `tuning-applied` in the config folder exists while anything non-stock is applied (admin only).
  Found at start: everything the sidecar can reach is reset (`reset all`), "Apply when Hitchwise starts" is turned
  off and the drawer explains. Windows ending the session skips Tauri's exit event, so a hidden top-level window
  (`win::session_end`) catches `WM_ENDSESSION` and resets and removes the marker; otherwise every restart would look
  like a crash.
- **"Survived a session"**: kept settings that ran at least 5 minutes and then saw a game end or a clean exit.
  Only then can they be applied at start, and never to a different card (`gpu_name`).
- **Countdown semantics**: a second change during a countdown still reverts to what was there before the first.
  After a revert the drawer offers the tried values again as an unapplied draft.
- **Settings ownership**: the tuning block of `settings.json` changes only through tuning commands (and by itself
  after a crash or driver reset); `set_settings` keeps the backend's copy, so the UI's older copy can't undo a
  driver-reset change. The drawer reads everything from `snapshot.tuning`.
- **Curves**: linear between points, flat beyond the ends; up immediately, down at most 4%/s and only 3 °C below the
  speed-up point; no temperature means Auto (the firmware has its own sensors). NVIDIA's minimum fan speed (30% here)
  means a curve can't stop a GPU's fans; Auto can.
- **Live test, elevated sidecar** (one UAC prompt, no Hitchwise window): on the RTX 3060, 150 W, core +50 and
  memory +100 were applied and read back exactly; the GPU fans went to 45% under Hitchwise's control and NVML
  reported the manual fan policy (no re-sets). With the heartbeat stopped, the watchdog put everything back to stock
  after 10 s; re-applied, then stdin closed: the sidecar reset and exited (code 0), and a fresh sidecar read 170 W,
  0, 0 and the fans back on the driver.
- **Live test, app without admin**: release build with tuning on; the drawer showed the card's real limits, its fans,
  "Needs administrator" and the PawnIO note. Footprint (dashboard open, tuning on, 30 s): 0.60% CPU, 131 MB. The
  sidecar exited with the app.
- **Known issue, motherboard fans on the test PC** (Gigabyte B760M E, ITE IT8689E): LibreHardwareMonitor lists six
  fan controls and accepts writes, but returns no speed or duty readings, so the effect of a write couldn't be
  confirmed. A second, read-only elevated run to capture LibreHardwareMonitor's report was declined. Set
  `HITCHWISE_LHM_REPORT=1` before starting Hitchwise (elevated, tuning on) and the sidecar adds that report
  (sensors and Super I/O registers) to `hitchwise.log` after three updates, for bug reports like this one. (First
  version wrote to a path named by the variable; the security review pointed out an elevated sidecar shouldn't
  write wherever a per-user variable says, so it goes through the log now. `nvml.dll` likewise loads from System32
  only.)
- **Not live-tested**: the full app elevated (Apply → countdown → Keep on real hardware, the crash marker, the
  Windows-shutdown hook, apply at start) and a real driver reset. Each piece is unit-tested or was exercised through
  the sidecar or the browser mock.

## Phase 16 implementation notes (clips and instant replay)

- **Capture and encode with `windows-capture` 2.0.1** (MIT; same `windows` 0.62 as Hitchwise): Windows Graphics
  Capture of the game's window (no cursor, no yellow border on Windows 11, minimum update interval 15 ms) and its
  `VideoEncoder`, which feeds Windows' MediaTranscoder with GPU surfaces (hardware H.264, MP4). Writing that by hand
  (Direct3D, frame pool, colour conversion, async encoder MFTs) would have been several times the code. The game's
  window is found by enumerating top-level windows by owning PID; the game process is never opened.
- **Window, not monitor, capture**: clips contain only the game, never Hitchwise's overlay, notifications or other
  apps. The Desktop Duplication fallback for true exclusive fullscreen isn't wired in; borderless is the advice.
- **Instant replay = rolling 4 s segment files**, each from its own encoder (so each starts on a keyframe), kept just
  long enough for the chosen length plus one segment (`clips::ReplayRing`). Saving sets a "rotate" flag so the
  segment being written closes at the next frame, waits for it, copies the newest parts (so rotation can't delete
  them mid-read) and joins them with a Media Foundation source reader/sink writer in passthrough (no re-encode),
  shifting timestamps. A 16 s clip of four parts saves in about 3 s; ffprobe finds no timestamp gaps across joins,
  and audio and video lengths agree within 6 ms.
- **Frames are throttled to 60 FPS** before encoding, whatever the game runs at.
- **Audio**: WASAPI loopback of the default output, with Windows converting to 16-bit 48 kHz stereo
  (`AUTOCONVERTPCM`). Each encoded frame takes the audio due up to its timestamp; when nothing plays (loopback
  delivers nothing), silence is padded in, so sound never drifts from picture.
- **Bug found in testing, fixed**: the first remux version called `MFShutdown` after a save. MediaTranscoder uses the
  same Media Foundation platform, so the live segment encoder stalled; capture surfaces it held exhausted the
  capture frame pool and frames stopped arriving. Media Foundation is now started once and left running. A debug
  heartbeat (frames in / encoded per 10 s) confirmed frames keep flowing after saves.
- **Second edge case, fixed**: a recording requested (or stopped) just as the game exited stayed pending and fired
  on the next game's first frame, writing an empty file. Requests are now cleared when capture stops, and a stop
  before the first frame cancels the start.
- **Footprint**, release, replay on, stand-in game at about 45 FPS, 1266x712: 0.88% CPU and 181 MB for Hitchwise's
  process tree (the encoding itself runs on the GPU). Replay is off by default.
- **Not done**: microphone, the Desktop Duplication fallback, and trimming the oldest part to the exact length
  (a 30 s replay is 30-34 s).

## Launch (2026-12-08): no donations, one public repository, GitHub Pages

- **Donations removed.** The Support link, the note under a session report and its `supportPromptDismissed` setting
  are gone from the app, and the Support buttons from the website. No address was ever set, so nothing live
  changed. Settings files that still carry the old field load as before (unknown fields are ignored).
- **One public repository, `rocketman6196-create/hitchwise`** (renamed from `Framesense-releases`; GitHub redirects
  the old name). It holds the releases, the issue forms and the website. The source repository stays private and
  keeps the name `Framesense`; it can't take the name `Hitchwise` now, because repository names ignore case.
- **The website moved to GitHub Pages**, at `https://rocketman6196-create.github.io/hitchwise/`, served from the
  public repository's `gh-pages` branch. A private repository can't serve Pages on a free account, so
  `scripts/publish-website.ps1` copies `website/` into a fresh commit and replaces that branch. The commit uses the
  GitHub no-reply address.
- **What Pages changes about the site**: it lives under `/hitchwise/`, so every path is relative (`404.html` is the
  exception; GitHub serves it at any depth). There are no `_headers` or `_redirects`: the Content Security Policy
  is a `<meta>` tag on each page, and the download buttons link straight to
  `releases/latest/download/Hitchwise-setup.exe`. `.nojekyll` stops GitHub from running Jekyll over the files.
- **The site was redrawn to match the redesigned app**: the same tokens and fonts (Space Grotesk, Inter, JetBrains
  Mono), screenshots of the new pages, and the Hitchwise mark as its icon. The hero has a frame-time trace that
  hitches and gets a cause for each hitch. It's an illustration and is labelled "example"; it stops off screen and
  stands still under reduced motion. On phones the hero shows the Frames card alone, and wide screenshots scroll
  sideways at a readable size.
- **Only measured or true claims**: the footprint numbers are the README's (0.24% CPU, 112 MB, frame capture not
  included). No reviews, download counts or anti-cheat results are invented; the "Tested with" table still says
  "Testing now".
- **v1.0.0 was built and published from the development PC**, not CI: the `RELEASES_TOKEN` secret was never
  created. The `v1.0.0` tag exists locally and isn't pushed, because pushing it would start the release workflow.

## After launch (2026-12-08): one icon everywhere, no anti-cheat claims

- **Every icon is the mark the app shows**: the volt frame-time line from `src/ui/icons.tsx` (`MARK_PATH`) on the
  app's background. `src-tauri/icons/app-icon.svg` is the one source, and `scripts/make-icons.ps1` draws the app,
  installer and Game Bar widget icons from it (`tauri icon`, plus the widget's padded tiles and splash screen). The
  share image draws the same mark in the chosen accent. Before this, all of them were still the cyan brackets from
  before the redesign.
- **Anti-cheat wording is removed; the safeguard stays** (the user's choice). The website has no anti-cheat
  section, "Tested with" table or "Can it get me banned?" question, the public repository has no anti-cheat issue
  form, and the app, README and announcement drafts no longer say anti-cheat has nothing to flag. The table never
  had a result in it. What stays is what the app does: it never injects into games, and the processes in
  `ANTI_CHEAT` (`crates/core/src/apps.rs`) still can't be closed from Background apps or opened to read their
  name. Their tooltip says the game needs them running. Earlier sections of this file mention anti-cheat as
  history.
- **Not a release**: the new icon reaches players with the next version. The website was published.

## Website on Cloudflare Pages (2026-12-08)

- **The site is at `https://hitchwise.pages.dev/`**, a Cloudflare Pages project named `hitchwise`. The user asked
  for Cloudflare Pages instead of GitHub Pages the day the GitHub Pages site went up.
- **Direct upload, no git connection**: `scripts/publish-website.ps1` copies `website/` (without its README) to a
  temporary folder and uploads it with `wrangler pages deploy`. The private source repository isn't connected to
  Cloudflare, and Wrangler runs on demand (`pnpm dlx`), so it isn't a dependency of the app.
- **A classic Pages project**: Wrangler 4.171 sends `pages project create` to Cloudflare Workers unless `--force`
  is given. The project was created with `--force`, which is needed only that once.
- **The upload runs beside its own `package.json`**: Wrangler puts a `.wrangler` folder next to the nearest
  `package.json` above the folder it runs in. From a bare temporary folder that was the user's home folder, and a
  `.wrangler` folder there makes Wrangler look for its sign-in in it and report "not logged in". If that ever
  happens again, delete `%USERPROFILE%\.wrangler` (the sign-in is in `%APPDATA%\xdg.config\.wrangler`).
- **At the root again**: paths in `404.html` start with `/`. `_headers` sets the Content Security Policy (the pages
  keep it in a `<meta>` tag too, for local previews) and caching; `_redirects` has `/download`, `/releases`, and
  the old `/hitchwise/...` paths.
- **Addresses that changed with it**: the canonical and share-image links, the privacy page's "hosted on" line, the
  public repository's README and website field, and the app's Website link (`links.rs`), which shipped in 1.0.2.
- **GitHub Pages is switched off** (the user's choice, over leaving a redirect): the public repository's `gh-pages`
  branch was deleted, which also turned Pages off, so `rocketman6196-create.github.io/hitchwise` answers 404. The
  Website link in 1.0.0 and 1.0.1 leads there until those copies update themselves.

## Integrated graphics on the GPU card (2026-12-08, shipped in 1.0.3)

- **The cause**: the sensor helper never lists Intel integrated graphics unless it runs elevated with PawnIO.
  LibreHardwareMonitor only creates that GPU from its Intel CPU, and the helper turns the CPU group on only with
  the driver (`IsCpuEnabled = driverEnabled`). So a PC with no graphics card had an empty GPU list and an empty
  GPU card. Seen on the development PC: Windows had the UHD 730 enabled, the helper reported the RTX 3060 alone.
- **Windows fills the gap, in the app, not the helper**: `win/adapters.rs` lists adapters with DXGI (NVIDIA, AMD
  and Intel by PCI vendor id; software and other vendors' virtual adapters are skipped), and `win/gpu_engine.rs`
  reads load and memory per adapter from the counters it already read per process. Both name an adapter by its
  LUID. `add_os_gpus` (`crates/core/src/snapshot.rs`) appends what the helper didn't list to the collector's copy
  of the feed, with ids `/windows/<luid>`. LibreHardwareMonitor's own D3D adapter class is internal, and turning
  its CPU group on without the driver wasn't tried: it would change what the helper does on every PC.
- **Which ones are missing**: per vendor, Windows' count minus the helper's count says how many, and a name the
  helper doesn't have says which. A GPU the helper lists stays the helper's, because only it knows temperature,
  clock and power. Windows has no temperature for the ones it adds, so their temperature reads "not reported".
- **Same name, same GPU**: a virtual display (Parsec on the development PC) is a second DXGI adapter with the
  rendering GPU's name and no load. Adapters with one name are folded into one, taking the higher reading. Two
  identical cards fold too; the dashboard shows one GPU anyway.
- **Load is the busiest 3D engine** of the adapter, summed over processes, as LibreHardwareMonitor's "D3D 3D".
- **Memory**: a card shows its own memory. Integrated graphics show their own plus what they share with the
  system, out of the total Windows lets them use, because nearly all of it is shared.
- **Also without the helper**: when the helper is down the GPU card now shows name, load and memory from Windows
  instead of "Sensor helper not running". Tuning reads the helper's feed directly and never sees these GPUs.
- **The GPU shown follows the work** (`GpuPicker`): the card unless it is idle (under 8%) while integrated
  graphics are busy (20% or more) for 5 samples. A busy card always wins, and with nothing busy the last choice
  stays. `GpuView.idle_card` names the idle card for the note on the GPU card. Game detection uses the busiest
  GPU's load for the same reason.
- **Not tested on a PC without a graphics card**: none was at hand. The development PC confirmed the adapter list,
  that DXGI and the counters agree on ids, and the readings; the rest is unit tests.

## Hitchwise becomes FrameCulprit (2026-12-08, version 1.1.0)

- **Why**: "Hitchwise" is a travel app and hitchwise.com is registered. The user chose FrameCulprit. Two earlier
  candidates fell through after being called free: framecause.pages.dev is "Framecause Studio", a documentary
  tool, and Hitchlens is an Unreal Engine stutter plugin. A web search and a domain lookup missed both; the
  hosting subdomains found them. FrameCulprit was clean on .com/.dev/.app, pages.dev, vercel.app, netlify.app,
  github.com and github.io. No trademark search was done.
- **What kept the old name, on purpose**:
  - The identifier `com.hitchwise.app`. It names `%APPDATA%\com.hitchwise.app` and
    `%LOCALAPPDATA%\com.hitchwise.app` (settings, history, logs, the WebView2 profile), so nothing had to be
    copied, unlike the FrameSense rename.
  - `hitchwise.db`, inside that folder.
  - The single-instance lock `Local\Hitchwise.SingleInstance`. A copy from before and one from after share the
    data, so they must never run together, and one lock name does that with no extra code.
  - The updater key files `hitchwise-updater.*` in `%USERPROFILE%\.tauri`. Same key, so 1.0.x accepts 1.1.0.
- **Everything else is FrameCulprit**: product name, `frameculprit.exe`, `frameculprit-sensors.exe`, the crates
  (`frameculprit`, `frameculprit_lib`, `frameculprit-core`), `FrameCulprit.Sensors`, the widget, the start-up
  entry, trace sessions, the NVIDIA profile prefix, environment variables, the log file, scripts and workflows.
- **Tauri's installer treats a new product name as a new program**: the uninstall key, the remembered install
  folder (`Software\<publisher>\<product>`), the default folder and the shortcuts are all named after it. Left
  alone, the update would have put FrameCulprit next to an untouched Hitchwise, with no shortcuts (an update
  makes none), and Hitchwise would have offered the update again at its next start.
- **The installer hook replaces Hitchwise** (`src-tauri/windows/installer-hooks.nsh`). Before installing, it
  reads Hitchwise's install folder from the registry and runs its uninstaller with `/S /UPDATE _?=<folder>`:
  silent closes a running copy, `/UPDATE` is what guarantees the data is kept, and `_?=` makes it run in place so
  the installer can wait for it. Then it deletes the uninstaller, the empty folder, Hitchwise's registry keys
  and its shortcuts. After installing, if this was an update, it clears `$UpdateMode` around Tauri's own
  shortcut functions so the Start menu shortcut is made (and the desktop one, if Hitchwise had one).
- **The app hands over the rest at start-up** (`migrate::from_hitchwise`): the start-up entry, with what Task
  Manager stored for it, so "Disabled" stays disabled (`autostart::rename_from`); trace sessions a crashed
  Hitchwise left running; and a one-time note in the window, shown only when settings from before exist.
  The marker is `renamed-from-hitchwise.txt` in the settings folder.
- **User folders are renamed when first used** (`win/folders.rs`): `Documents\Hitchwise`, `Pictures\Hitchwise`
  and `Videos\Hitchwise` become `...\FrameCulprit` if that doesn't exist yet. Nothing stores paths into them
  (a clips folder the user picked is stored, and isn't touched). If Windows refuses, the old folder stays and a
  new one is used.
- **NVIDIA driver profiles** named "Hitchwise: ..." or "FrameSense: ..." still count as the app's own.
- **Public addresses**: the public repository is renamed to `rocketman6196-create/frameculprit`. Copies of 1.0.x
  ask the old address for `latest.json` and follow GitHub's redirect, which lasts as long as nobody creates a
  repository with the old name. The website is a new Cloudflare Pages project, `frameculprit.pages.dev`; the old
  project `hitchwise` stays, holding only a redirect to it, because 1.0.2 and 1.0.3 open that address.
- **The website's hero screenshot and share image were redone**, the only two images that showed the name. The
  hero is `pnpm dev` at `/?shot` (full sensors, no benchmark banner), 1440 x 1284 at 1.667 scale, saved as WebP.
  The share image now has a source, `scripts/og-image.html`, with the command that draws it.
- **The sidebar's footprint line** reads "FrameCulprit: 0.4% CPU · 118 MB". "FrameCulprit itself:" didn't fit.
- **Older sections and released changelog entries keep the name they were written with.**

## Benchmarks removed; recording at a chosen frame rate (2026-12-09, version 1.2.0)

- **Why**: the user asked to remove the benchmark and to add screen recording "at any FPS".
- **Recording already existed** (Phase 16, "Clips"): the game window through Windows Graphics Capture into the
  GPU's H.264 encoder. It was fixed at 60 FPS, could only be started with a hotkey, and sat under a tab called
  Clips, so it looked missing. 1.2.0 extends it; there is no second recorder, no new bundled program, and still no
  injection.
- **What went**: `benchmark.rs` in both crates, the Alt+B hotkey, the three commands, the per-frame buffer in
  `presentmon.rs`, the frames CSV, the strip, the Benchmarks settings tab, the widget's BENCH line.
- **What stayed, so saved data still loads**: `ReportKind::Benchmark`, `SessionReport.label`, the `kind` column,
  the v2 migration and the kind filter in `Store::previous`. A row whose JSON doesn't parse is skipped, so removing
  the variant would have hidden old runs with no way to delete them. The History filter and the *Benchmark* pill
  show only when such runs exist. Files in `Documents\FrameCulprit\Benchmarks` are never touched. An old
  `settings.json` with a `benchmark` key loads without a notice and loses the key at the next save (checked on
  this PC).
- **"Save every session's sensors to CSV"** lived on the Benchmarks tab; it is under General now.
- **The overlay layout "Benchmark nerd"** kept its stored value (`benchmarkNerd`), which is in settings and
  profiles. After 1.2.1 its label became "Everything", since its description already began with that word and
  "Benchmark" pointed at a feature that's gone; only the label changed.
- **Frame rate**: `ClipSettings.fps`, 15 to 240, default 60; buttons for 30, 60, 120, 144, 240 and a box for any
  whole number (the user's choice of the three options offered).
- **A schedule, not a minimum gap** (`clips::FramePacer`). The old throttle dropped a frame that came sooner than
  a frame interval after the last one kept. For a rate that doesn't divide the screen's, that halves it: 50 FPS
  on a 60 Hz screen drops every other frame (16.7 ms is under 20) and gives 30. The pacer keeps a due time every
  `1 / fps` instead, so five frames in six are kept. Windows is asked for frames at most twice as often as the
  rate (`MinUpdateInterval`, where Windows has it), so the pacer has frames near its schedule to pick from.
- **Files play at the chosen rate even when fewer frames arrive.** Windows' MediaTranscoder writes a constant
  frame rate and repeats frames to fill it. So the app shows the new frames a second going in
  (`ClipStatus.capture_fps`), and the texts say "new frames", not "frames".
- **Measured** (this PC: Core i5-14400, RTX 3060, screen at 60 Hz; an ffplay test-pattern window of 1282×752
  added as a custom game; counted with `ffprobe -count_frames`):
  30 asked → 308 frames in 10.27 s; 60 → 617 in 10.28 s; 50 → 514 in 10.28 s; 144 → 1483 in 10.30 s, a 144 FPS
  file, while the app counted 60 new frames a second. With replay on, a recording kept 60 FPS while the setting
  changed to 30, the replay joined 6 parts into 21.4 s, and capture restarted at 30 when the recording ended.
- **Measured at 100 Hz** (the screen switched to 100 Hz for the test, with the user's go-ahead, then back): a
  window that redraws as fast as it can (a tkinter loop with no timer, 962×572), 100 asked → 1028 frames in
  10.28 s, and the app counted 100.0 new frames a second. The ffplay window gave only about 64 there: ffplay
  redraws on Windows' 15.6 ms timer, so it is the wrong source above 60.
- **Not measured**: rates above 100 (this screen's limit), and the fallback that retries at 60 FPS when an
  encoder refuses a higher rate (this encoder accepted 144). Public text says "15 to 240 FPS, up to what your
  screen shows"; it doesn't claim a tested 240.
- **A recording could end after one frame**, in 1.1.0 too. Starting a recording clears the request and then
  opens the encoder, which takes up to half a second; the once-a-second `Clips::update` saw neither a request nor
  a recording and stopped the capture. The first test hit it. Now the recording is marked before the request is
  cleared, under the request's lock, and readers check the request first.
- **Tests were driven through the WebView's debugging port** (`toggle_recording`, `save_replay`, `set_settings`,
  the commands behind the buttons), because key presses sent from a script didn't reach the registered hotkey.
  The hotkeys call the same functions and their registration didn't change, but they weren't pressed in this test.
- **Seen and left**: with replay and a recording both running, about 55 new frames a second went in during the
  first ten seconds instead of 60; opening a new replay segment every 4 seconds holds the capture thread for a
  moment. It was like that before.
- **A Record strip** shows on every page while a game runs, where the benchmark strip was. The Settings tab is
  called Recording.
- **Not done**: a list of recordings inside the app, the microphone, finishing a recording when Windows itself
  shuts down.
- **The website's hero screenshot was redone** (it showed the benchmark strip): `pnpm dev` at `/?shot`, 1440 x
  1284 at 1.667 scale, WebP. `?shot` now only means full sensor access.

## Open source (2026-12-09)

- **The source is public**, under the MIT licence, in `rocketman6196-create/frameculprit`: the repository that
  already held the releases and issue forms, so code, downloads and bug reports are in one place (the user's
  choice of the three options offered). Its Releases weren't touched, so the updater and the download links work as
  before.
- **One commit per published version, not the private history.** Every commit in the private `Framesense`
  repository carries a personal e-mail address, and the history holds older names and removed text. The public
  `main` gets each version as a single commit authored with the GitHub no-reply address, on top of what was there
  (no force push). `scripts/publish-source.ps1` makes it from the committed tree, so only tracked files go out.
- **`docs/releases-repo/` is gone**: its issue forms are now this repository's `.github/ISSUE_TEMPLATE/`, and its
  README's download and report links are at the top of the main README.
- **CI also runs on `main`**, so pushes to the public repository are checked; Actions minutes are free there.
  `release.yml` still runs only on a `v*` tag, and none is pushed.
- **The copyright line names the GitHub account**, `rocketman6196-create`, not a person.

## Recordings list (2026-12-09, after 1.2.1)

- **Where**: History, as a second view (Sessions / Recordings), not a seventh page: Ctrl+1 to Ctrl+6 stay as they
  are, and both views are "what happened while you played".
- **What is listed**: only files named the way FrameCulprit names them (`<game> <time> replay|recording.mp4`) in the
  clips folder chosen now. A folder the user picked may hold their own videos, which are never listed or touched.
  Files in a folder used before the setting changed aren't listed.
- **The window sends names, never paths**: every action takes the file name from the list, and the backend accepts
  it only if it is one of those names with no separators or drive, then joins it to the clips folder
  (`recordings::is_own_file_name`). Checked live: `..\` names and other paths are refused.
- **Length** comes from the MP4's own header (`moov` → `mvhd`), read without decoding (`recordings::mp4_duration_s`);
  a recording still being written has no header yet and shows "—". Checked live against ffprobe (6.1333 s both).
- **Delete** moves the file to the Recycle Bin (`SHFileOperationW` with undo) after a confirm dialog, so a mistake
  can be undone. Play goes through the desktop shell, so the player runs without admin rights even when
  FrameCulprit is elevated.
- **No thumbnails** for now: they'd need a frame decoded per file.

## Visual polish (2026-12-13, Phase A of the look-and-recording plan)

- **Why**: the user asked to make the app look better and chose "polish the current style" over a redesign. The
  rule in `tokens.css` stands: colour means status only. The new depth is neutral light (a 3 % lighter top
  fading into the surface, a one-pixel top highlight, a soft shadow); only live things glow, in status colours.
- **New tokens**: `--surface-hi`, `--surface-grad`, `--edge-hi`, `--shadow-card`, `--shadow-lift`,
  `--accent-glow`, `--hot-glow`, `--dur-page`. Cards, sections, tiles, buttons, banners, history rows and the game
  chip use them.
- **The menu marker slides**: `NavRail` measures the current item (`offsetTop`, refreshed by a ResizeObserver)
  and moves one marker there. Until it has measured (and in a test DOM, where nothing has a size) each item marks
  itself as before, so the menu never shows no marker.
- **Pages fade in**: the page wrapper is keyed by page, so its 240 ms entrance plays on every switch. Only opacity
  and transform animate. `base.css` already turns every animation off under "reduce motion".
- **The recording dot pulses instead of blinking** (a ring swelling out of the dot), in the strip, the Recording
  page, the menu and the Record button. The overlay's dot still blinks: it is read at a glance during a game.
- **Spacing**: off-grid gaps and paddings (6, 9, 10, 14 px) are now `--space-*`. Control sizes (the switch, the
  checkbox, the overlay's numbers) stay in px, since they aren't spacing.
- **One palette**: the overlay's translucent panels are `color-mix` of the tokens. The share card, drawn on a
  canvas that can't read CSS variables, takes its colours from `src/lib/palette.ts`.
- **`src/styles/tokens.test.ts` now exists** (`tokens.css` already claimed it did). It checks that every
  `var(--x)` in the window's and the overlay's stylesheets is declared, that `palette.ts` equals `tokens.css`, and
  WCAG AA contrast for text on every surface, status colours on cards, and every pickable accent both ways. It reads
  the files with `node:fs`, because Vitest hands CSS imports to tests as empty strings. The module name sits in a
  variable so TypeScript doesn't look for Node's type definitions, which the app doesn't install: they would change
  timer types everywhere.

## Smooth recording (2026-12-16)

- **What was wrong**: the user's recording had every frame on time, but 60-65% of them repeated the one before.
  Windows Graphics Capture lends each picture: once the callback returns, the next picture is drawn into the same
  texture. `windows-capture` 2.0.1 keeps a pool of one and its `VideoEncoder::send_frame` queues that texture without
  copying it, so the encoder, a few frames behind, read some pictures several times and others never. Reproduced
  with a numbered test window: 1.2.1 at 60 FPS gives 18 different pictures a second. Earlier tests only counted
  frames, which is why it was missed; `scripts/check-recording.ps1` counts different pictures.
- **Our own encoder** (`clips/picture.rs`, `file.rs`, `engine.rs`) replaces that crate's; it still does the capturing.
  The GPU's video processor copies each picture into a pooled NV12 texture (BT.709, limited range) within the
  callback. An engine thread writes them to an `IMFSinkWriter`. Opening and closing files is on other threads, and
  the next replay segment is opened ahead of time, so a change of segment loses no picture.
- **A texture is reused only when the encoder is done with it**, which the sink writer's statistics say
  (`llLastTimestampEncoded`; there are no B-frames, so it is in order). Tracked samples and attributes on the sample
  don't work: the encoder copies attributes to its output, which the MP4 writer holds for a second.
- **Even slots** (`clips::SlotClock`): one slot every 1/fps, each picture in the nearest, repeats only where none
  came. A picture may be 0.4 slots early or 1 slot late before one is left out or repeated. Early is under a half so
  that a 30 FPS file of a 60 Hz screen takes the pictures at its slots, not those halfway. Files stay constant-rate,
  which editors prefer.
- **Sound by timestamp** (`clips::SoundTrack`): it used to be placed by when it arrived, which put it 117 ms ahead.
  WASAPI stamps every packet with the clock the pictures use. Windows delivers nothing at all while the PC is
  silent, so counting sample frames can't work.
- **A recording keeps its size.** A resized window is scaled into it with black bars; replay starts a new segment.
- **Measured** (i5-14400, RTX 3060, 60 Hz): 60 FPS 59.9 different pictures/s, 30 FPS 30.0, a 144 FPS file 59.7 (the
  screen's rate); ten minutes of recording plus replay with none lost, 13% of one core (debug build), memory level
  at about 185 MB. Not measured: a real game, and screens above 100 Hz.
- **Known and left**: NVIDIA's encoder keeps six small handles for every file opened. With replay on that is about 90
  a minute (1.2.1 kept three times as many), all released when FrameCulprit closes.
- **The 30 FPS setting isn't raised for anyone.** The Recording page says when it is below the screen's rate and
  offers 60.

## DLSS and Frame Generation (2026-12-16)

- **What can be known from outside the game**: frames and when they came, not which upscaler is on, and never what the
  FPS would be without it. So there is a live split of rendered and generated frames, and a comparison of three
  modes that the player sets and measures one after the other. The game process is still never opened.
- **Generated frames are found by timing** (`core/framegen.rs`), over 3 seconds: frames within 1.5 ms (and 15 % of a
  slow frame) of their neighbour, at most three in a row, at 28 % of all frames or more; it ends below 10 %. Menus at
  thousands of FPS, ordinary stutters and evenly uneven games don't match (tested). One such frame's time is added to
  the rendered frame after it, before anything counts it, so every statistic is of rendered frames without knowing
  about this. When the state changes, the 60 s window starts again: lows of mixed frames mean nothing.
- **Evenly spaced generated frames aren't split and the app says so.** PresentMon's `--track_frame_type` is off: it
  isn't documented to recognise DLSS and rows can stop with it (PresentMon issue #758). `MsBetweenSimulationStart`
  stays "NA" without another beta option, so it isn't used either.
- **"On screen" means on screen.** Generated frames that PresentMon reports as never displayed are shown apart and not
  counted. Without Frame Generation nothing changes: every frame counts, as in other FPS counters.
- **About 1,000 stutters a minute** were counted in the user's game, though spikes within 100 ms are merged. Two causes:
  the median was that of the generated frames, so every rendered one was a spike; and, very likely, rows with a
  timestamp far off, which emptied the window and the merging with it. `frames::CaptureClock` now checks each
  timestamp against the frame times, which do add up (within 1 % in every saved session over 5 minutes). The second
  cause is inferred: no raw capture of that game exists yet.
- **The comparison** (`core/dlss.rs`): 5 s countdown, 30 s measured, at least 20 s of them with frames. Saved per game
  and mode (`dlss_results`, schema version 3, added next to the existing tables; 1.2.1 still opens the file). A result
  that doesn't fit its row is kept with a warning, since only the player knows the setting.
- **Checked live** with a stand-in for PresentMon that plays made-up frames, modelled on the history: 41 / 69 / 109 FPS measured for frames
  of 24.5 ms, 14.5 ms and 18.3 ms with one generated each; the pattern from the user's history reads 51 = 20 + 31 with
  3 stutters. Not yet checked with a real game.

## RAM pressure and unknown stutters (2026-12-31, after 1.3.0)

- **Why**: the development PC's 25 saved sessions. "RAM pressure" was the top verdict in 10 of them and the log had 137 RAM
  alerts, yet RAM peaked at 69 to 83 %. In the three long sessions since 1.3.0, 235 of 462 stutters were "unknown".
- **RAM pressure came from `Pages Input/sec` alone.** The counter also counts ordinary file reads (opening programs,
  mapped files), which a game that streams its world does all the time. It now needs 85 % of RAM in use as well
  (`ram::paging_active`); over 90 % still counts by itself. The verdict outranks CPU and GPU, so false ones hid the
  real answer. Not proven: that every one of those verdicts was false. No raw recording of those sessions exists.
- **Unknown stutters use the frame's own timings** (`frames::SlowPart`): the GPU's work, or the time until the game
  handed the frame over, when it makes up at least half of the extra time. The GPU's slowest of the frame and the
  two before it counts, since the CPU runs ahead, and it is asked first, since a game waiting for it looks busy.
  It says where the time went, not why, and is only used when nothing on the PC stood out.
- **A version before this one skips sessions saved with the new causes** (`row_to_report`), without losing them.
- **Alerts back off** within one game: 5, 10, 20, then 40 minutes.
- **Checked live** with a stand-in for PresentMon. It also showed a limit that was there before: on a busy PC, a stutter
  that nothing caused can be put down to an app that happened to wake up in the same second.

## Session timeline (2026-12-31, after 1.3.0)

- **What is kept** (`core/timeline.rs`): FPS, the worst frame, CPU and GPU temperature and load, VRAM and RAM. One point
  a second; when there are more than 1,200, neighbours are merged and the step doubles. Merging averages FPS
  and load, and keeps the worst frame and the highest temperature and memory use, so a dip or a peak never disappears.
  Memory and file size stay small however long the session is.
- **Stutters are kept apart from the points**, with their time, length and cause: the 1,000 longest, and the report's
  own count for the total.
- **No frames is a gap, not 0 FPS.** One second missed because the app's own tick came late is filled in with the second
  before it (without its worst frame), or every session would seem to have holes. Only while the step is one second.
- **Its own table** (`timelines`, schema version 4), so the History list doesn't load it. Saved in one transaction with
  the session and deleted with it. It also stores the session's start time: 1.3.0 can delete a session without knowing
  about timelines, and SQLite may give that number to a new one.
- **Three graphs on one time axis**, not one with several scales. Colour still means status only: the GPU is a solid
  line, the CPU a dashed one.
- **Checked live** with the stand-in for PresentMon: stutters land where they were made.
- **Footprint** beside 1.3.0 (release builds, stand-in game, no admin, three 14 s runs each): 134 to 137 MB minimised and
  156 to 163 MB with the dashboard open, the same as 1.3.0. CPU varied more between runs (0.63 to 1.07 % open) than
  between the versions.

## Culprits and trends (2026-12-31, after 1.3.0)

- **Being busy at a stutter isn't enough to be named.** The live tests of the two parts before this one blamed about half
  of the stutters of a stand-in game, which nothing on the PC had caused, on apps that happened to be active. A list of
  repeat culprits would have collected exactly those. So the same check also runs at an ordinary moment every two seconds
  (`StutterMatcher::ordinary`): 3 seconds back, only while the game draws, at least 1.5 seconds from any stutter. A
  report stores how many moments were checked and what was busy at them.
- **An app is listed** (`core/insights.rs`) with 5 stutters or more in at least 2 of the last 10 sessions, at least twice as many as
  its share of ordinary moments gives, and further from that than chance wanders (two standard deviations of a
  count). Chance is worked out per session, with one extra hit added so that a few checks aren't taken for "never".
  Apps that fail only the comparison are named as "not suspects", since a report does show them.
- **Sessions before 1.4.0 can't name culprits**, having nothing to compare with. They do count for the graph, from 1.3.0 on:
  before that, generated frames counted as stutters and spoiled the lows. The report's `renderedFps` key tells.
- **Causes of single stutters stay as they were**: the best match at that moment. Only the list over sessions is stricter.
- **A shift in frame rate** needs 3 sessions on each side, compared up to the next change, 10 % between the middle ones, and
  more than twice the usual distance from the middle. The last rule is there because the 1% low of one game here went
  from 22 to 53 FPS within three sessions with nothing changed. The wording is "since", never "because of".
- **Average FPS in the graph is of rendered frames**, or switching Frame Generation on would look like a faster PC.
- **The buttons only fill in the profile editor.** Close means "until the game ends", so the app comes back. A game
  without its own profile starts from a copy of Default, also when opened from the top bar; an empty one replaced the
  Default settings for that game without saying so. The driver's FPS cap isn't copied, since it's set per game.
- **Checked live** (release build, stand-in for PresentMon, two small helper apps): an app busy only at stutters was listed
  after two sessions, 24 of 24 stutters with 2 expected by chance. One busy for 150 ms of every 1.2 s wasn't: in a
  session where nothing caused the stutters it was blamed for 4 of 12, but also found at 6 of 12 ordinary moments.
  Footprint: 0.30 % CPU and 130 MB minimised, 0.69 % and 165 MB open. Not yet checked with a real game.
