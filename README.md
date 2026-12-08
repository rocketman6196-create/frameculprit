# Hitchwise

**Explains your game's performance.** Live FPS with 1% and 0.1% lows, a frame-time graph, CPU, GPU and RAM
health, what causes each stutter, which background apps cost you frames, and what to change. Free, for Windows 10
and 11.

**It never injects into games.** Hitchwise reads only from Windows and your hardware sensors, so anti-cheat
systems have nothing to flag.

**Website:** [rocketman6196-create.github.io/hitchwise](https://rocketman6196-create.github.io/hitchwise/)

## Download

**[Download the latest version](https://github.com/rocketman6196-create/hitchwise/releases/latest/download/Hitchwise-setup.exe)**
· [All versions and release notes](https://github.com/rocketman6196-create/hitchwise/releases)

Run `Hitchwise-setup.exe`. It installs for your account only and needs no admin rights. Once installed, Hitchwise
updates itself: when a new version has downloaded, it shows **Restart to update** (never while you're in a game).

### "Windows protected your PC"

The installer isn't code-signed yet, so SmartScreen may show this the first time. Click **More info**, then
**Run anyway**. Each release lists the installer's SHA-256 so you can check your download:

```powershell
Get-FileHash .\Hitchwise-setup.exe
```

## Privacy

No account, no ads, no telemetry. Hitchwise connects to the internet for only two things:

- a daily check here for a new version (Settings → About; you can turn it off), and
- a once-a-second ping to a game-server region you pick in the Network panel (off until you choose one).

## Report a problem

In Hitchwise, open Settings → About → **Copy diagnostics**, then
[open a bug report](https://github.com/rocketman6196-create/hitchwise/issues/new/choose) (there are
also forms for beta test reports and anti-cheat results) and paste
them. Diagnostics list versions, hardware and permissions, and the last crash, but not your name or files.

## Price

Hitchwise is free: no account, no ads, no paid tier.

---

This repository holds the installers, the release notes and the website (the `gh-pages` branch). Hitchwise's
licence and the third-party licences it ships with are in `THIRD-PARTY-LICENSES.txt` in the install folder.
