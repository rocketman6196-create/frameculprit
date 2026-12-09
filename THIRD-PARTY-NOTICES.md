# Third-party software

FrameCulprit ships with or downloads these components.

| Component | Use | Licence |
|---|---|---|
| [Intel PresentMon](https://github.com/GameTechDev/PresentMon) 2.6.0 console app | Frame timing via ETW (bundled as `presentmon.exe`) | MIT |
| [.NET](https://dotnet.microsoft.com) 10 runtime (self-contained) | Runs the sensor sidecar | MIT (with its own third-party notices) |
| [LibreHardwareMonitorLib](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor) 0.9.6 | CPU/GPU sensors in `frameculprit-sensors.exe` | MPL-2.0 (some parts differ; see its THIRD-PARTY-NOTICES) |
| [Tauri](https://tauri.app) 2 | App shell | MIT / Apache-2.0 |
| [React](https://react.dev) | UI | MIT |
| [zustand](https://github.com/pmndrs/zustand) | UI state | MIT |
| [SQLite](https://sqlite.org) (bundled through [rusqlite](https://github.com/rusqlite/rusqlite) 0.40) | Session history and profiles | Public domain (rusqlite: MIT) |
| Chakra Petch, IBM Plex Sans, JetBrains Mono (via [@fontsource](https://fontsource.org)) | Fonts | SIL Open Font License 1.1 |

Not bundled: the [PawnIO](https://pawnio.eu) driver is installed separately by the user (`winget install namazso.PawnIO`).

The installer ships the full licence texts of all of these, and of every Rust crate, NuGet package and npm package
bundled with them, as `THIRD-PARTY-LICENSES.txt` in the install folder. `pnpm notices`
(`scripts/collect-licenses.ps1`) generates it; release builds run it automatically.
