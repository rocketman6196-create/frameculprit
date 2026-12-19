# r/pcgaming launch post

**Title**

I made a free performance monitor that tells you *why* your game stutters, not just your FPS

**Body**

Most overlays show FPS and temperatures, and leave you to guess what's wrong. I wanted something that says it
plainly, so I built FrameCulprit (free, Windows 10/11): https://frameculprit.pages.dev/

What it does:

- **FPS, 1% and 0.1% lows and a frame-time graph**, from Windows' own event tracing (Intel PresentMon). Nothing
  is injected into the game.
- **Says what's limiting you**: CPU-bound, GPU-bound, thermal throttling, VRAM full, RAM pressure or a frame cap,
  with what to try. Each stutter gets a likely cause (shader compilation, a disk burst, a background app waking up).
- **Background apps** that cost you frames, with safe closing, and "close until the game ends" for sync apps.
- **PC check**: refresh rate, monitor plugged into the motherboard, RAM without XMP/EXPO, single-channel RAM,
  PCIe link, power plan and more.
- **A/B compare** of any two sessions, and what changed between them (driver, Windows, game update).
- Overlay, alerts, per-game profiles, an FPS cap set in the NVIDIA driver, game recording at a frame rate you choose with instant replay, and fan curves /
  power limit / clock offsets that undo themselves if anything goes wrong.

It never touches the game process. CPU temperature uses the optional, signed PawnIO driver, which you can skip.

It's free, with no account, no ads and no telemetry. It only goes online to check for updates (once a day, from
GitHub), and to ping a server if you pick one. The installer isn't code-signed yet, so Windows SmartScreen will warn
you; the website explains why and how to check the file.

It was built and tested mostly on one PC [and by N beta testers], so AMD, Intel Arc and laptop reports are very
welcome: https://github.com/rocketman6196-create/frameculprit/issues. Happy to answer anything here.

[Screenshot: the dashboard with the bottleneck verdict]
