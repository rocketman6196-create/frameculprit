# Beta testing

FrameCulprit was built and tested on one PC (i5-14400, RTX 3060, Gigabyte B760M E, Windows 11, English). This is
what still needs checking on other hardware before announcing, and how testers report it.

Testers report through the public releases repo's **Beta test report** issue form (one per PC). It asks for
**Settings → About → Copy diagnostics**, which lists Windows, CPU, GPUs and drivers, admin and PawnIO, and what
works on that PC (clip capture options, what tuning can control).

## Test matrix

Status: ✅ passed · ⚠️ works with a known issue · ❌ broken · — not tested yet

| Configuration | Install + update | Sensors | Frame timing | FPS cap | Clips | Tuning |
|---|---|---|---|---|---|---|
| NVIDIA desktop (RTX 3060, test PC) | ✅ | ✅ | ✅ | ✅ | ✅ | ⚠️ motherboard fan readings missing |
| AMD Radeon desktop | — | — | — | guidance only | — | fans only |
| Intel Arc desktop | — | — | — | guidance only | — | guidance only |
| Laptop, hybrid graphics (iGPU + NVIDIA/AMD) | — | — | — | — | — | — |
| Ryzen CPU (with its Radeon iGPU on) | — | — | — | — | — | — |
| Windows 10 22H2 | — | — | — | — | — | — |
| Non-English Windows | — | — | — | — | — | — |
| No WebView2 installed (fresh Windows 10) | — | — | — | — | — | — |

What each column means:

- **Install + update**: the installer runs without admin (WebView2 is downloaded if missing), FrameCulprit starts,
  About shows the version, and the next release installs through the update banner.
- **Sensors**: CPU and GPU temperatures (CPU needs admin + PawnIO), loads, clocks, VRAM, RAM, drives. The GPU card
  shows the **discrete** card, not integrated graphics.
- **Frame timing**: FPS, 1% and 0.1% lows, the frame-time graph and the bottleneck check in a real game, as admin and
  through "Allow without admin".
- **FPS cap**: NVIDIA: the cap from the game's profile shows in NVIDIA Control Panel and holds in the game. AMD and
  Intel: the profile editor points to the right place.
- **Clips**: instant replay saves a playable MP4 with sound; recording starts and stops. On Windows 10 a yellow
  border around the game is expected while capturing.
- **Tuning** (admin): a fan curve and a +50 MHz core offset apply, revert after 15 s without "Keep", and Reset to
  stock puts everything back. Close FrameCulprit while tuned and check the card is at stock (`nvidia-smi -q -d POWER`)
  and the fans are back on Auto.

## Configurations to check in particular

- **Ryzen 7000/9000 desktops and laptops** list an integrated Radeon next to the real card. FrameCulprit ranks
  NVIDIA, then Radeon RX/PRO and Intel Arc A/B cards, then integrated graphics (`snapshot::primary_gpu`). Check the
  GPU card names the discrete card.
- **Windows 10 and Windows 11 before 24H2** lack some Windows Graphics Capture options (hiding the border and the
  cursor, the update interval). Clips asks only for what the system supports; the diagnostics' "Clips:" line shows
  which ones that is.
- **Non-English Windows**: performance counters are added by their English names, the sidecar runs with invariant
  culture, and the Performance Log Users group is found by SID, so nothing should depend on the language. Check the
  CPU clock, disk speeds and per-app GPU use show up.
- **Motherboard fans**: report the board and Super I/O chip from the diagnostics. Elevated, with tuning on, setting
  `FRAMECULPRIT_LHM_REPORT=1` before starting FrameCulprit makes the sensor helper add LibreHardwareMonitor's full
  report to `frameculprit.log` (Settings → About → Open logs folder) after three updates.

## Before announcing

1.0.0 and later are out, so testers install the current release from https://frameculprit.pages.dev/download and
get fixes through the update banner.

1. Ask for testers on the hardware the matrix is missing ([announce/beta-call.md](announce/beta-call.md)). Reports
   come in through the beta report issue form.
2. Fill the test matrix from their reports; fix what crash files and reports show, and release the fixes as usual
   ([RELEASING.md](RELEASING.md)).
3. Post the launch drafts in [announce/](announce/), naming only hardware that's in the matrix.

A fix worth trying on testers' PCs before everyone gets it can still go out as a pre-release (`v1.2.2-beta.1`):
the updater never offers pre-releases, so only people who install it by hand get it.
