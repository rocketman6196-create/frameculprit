"""Writes the bottleneck-engine fixtures: one NDJSON file per scenario, one EngineInput per second.

The format is exactly what FrameCulprit records with FRAMECULPRIT_RECORD=<file>, so a real session can replace or
join these. The values here are typical readings for each situation, with seeded jitter so files are stable.

    python generate.py
"""

import json
import random
from pathlib import Path

HERE = Path(__file__).parent
SECONDS = 20


def base(rng, t):
    return {
        "tMs": 1_760_000_000_000 + t * 1000,
        "game": "Test Game",
        "gamePid": 4242,
        "capturing": True,
        "paused": False,
        "avgFps": None,
        "capFps": None,
        "gpuBusyPct": None,
        "cpuBusyPct": None,
        "recentStutters": 0,
        "stutterCauses": [],
        "gpuLoad": None,
        "gpuTemp": round(rng.uniform(66, 71), 1),
        "gpuThrottleC": 83.0,
        "gpuClockMhz": round(rng.uniform(1880, 1900)),
        "vramUsedMb": round(rng.uniform(6800, 7100)),
        "vramTotalMb": 12288.0,
        "cpuLoad": None,
        "cpuMaxCore": None,
        "cpuTemp": round(rng.uniform(62, 68), 1),
        "cpuThrottleC": 100.0,
        "cpuThrottleMeasured": True,
        "cpuClockMhz": round(rng.uniform(4600, 4700)),
        "ramUsedPct": round(rng.uniform(48, 52), 1),
        "pagingMbS": 0.0,
        "pagingActive": False,
        "topApp": {"name": "chrome.exe", "mb": 1830.0, "processes": 14},
    }


def u(rng, lo, hi, digits=1):
    return round(rng.uniform(lo, hi), digits)


def gpu_bound(rng, t, s):
    s.update(game="Apex Legends", avgFps=u(rng, 135, 150), gpuBusyPct=u(rng, 95, 98), cpuBusyPct=u(rng, 55, 70),
             gpuLoad=u(rng, 96, 99), cpuLoad=u(rng, 30, 40), cpuMaxCore=u(rng, 65, 80))


def gpu_bound_stuttering(rng, t, s):
    gpu_bound(rng, t, s)
    s.update(recentStutters=4, stutterCauses=[
        {"kind": "diskIo", "process": "steam.exe", "count": 3},
        {"kind": "unknown", "process": None, "count": 1},
    ])


def cpu_bound(rng, t, s):
    s.update(game="VALORANT", avgFps=u(rng, 280, 320), gpuBusyPct=u(rng, 40, 55), cpuBusyPct=u(rng, 92, 97),
             gpuLoad=u(rng, 45, 60), cpuLoad=u(rng, 35, 45), cpuMaxCore=u(rng, 92, 100))


def cpu_bound_no_frames(rng, t, s):
    cpu_bound(rng, t, s)
    s.update(capturing=False, avgFps=None, gpuBusyPct=None, cpuBusyPct=None)


def capped(rng, t, s):
    s.update(game="Counter-Strike 2", avgFps=u(rng, 238.5, 240.4), capFps=240.0, gpuBusyPct=u(rng, 45, 55),
             cpuBusyPct=u(rng, 50, 65), gpuLoad=u(rng, 50, 60), cpuLoad=u(rng, 25, 32), cpuMaxCore=u(rng, 60, 75))


def gpu_thermal(rng, t, s):
    gpu_bound(rng, t, s)
    if t < 12:
        s.update(gpuTemp=u(rng, 78, 81), gpuClockMhz=round(rng.uniform(1940, 1960)))
    else:
        s.update(gpuTemp=u(rng, 84, 86), gpuClockMhz=round(rng.uniform(1690, 1710)))


def cpu_power_limit(rng, t, s):
    cpu_bound(rng, t, s)
    s.update(cpuTemp=u(rng, 68, 72))
    s.update(cpuClockMhz=round(rng.uniform(4690, 4710)) if t < 12 else round(rng.uniform(4090, 4110)))


def vram_full(rng, t, s):
    gpu_bound(rng, t, s)
    s.update(vramUsedMb=round(rng.uniform(11850, 12000)), recentStutters=4)


def ram_pressure(rng, t, s):
    gpu_bound(rng, t, s)
    s.update(ramUsedPct=u(rng, 92, 94), pagingMbS=u(rng, 20, 40), pagingActive=True,
             topApp={"name": "chrome.exe", "mb": 3174.0, "processes": 31})


def file_loading(rng, t, s):
    """A game streaming its world: heavy page reads, but a quarter of the RAM is free."""
    gpu_bound(rng, t, s)
    s.update(ramUsedPct=u(rng, 73, 77), pagingMbS=u(rng, 20, 200), pagingActive=False)


def unclear(rng, t, s):
    s.update(avgFps=u(rng, 85, 95), gpuBusyPct=u(rng, 60, 70), cpuBusyPct=u(rng, 55, 65),
             gpuLoad=u(rng, 70, 80), cpuLoad=u(rng, 25, 35), cpuMaxCore=u(rng, 60, 75))


SCENARIOS = {
    "gpu_bound": gpu_bound,
    "gpu_bound_stuttering": gpu_bound_stuttering,
    "cpu_bound": cpu_bound,
    "cpu_bound_no_frames": cpu_bound_no_frames,
    "capped": capped,
    "gpu_thermal": gpu_thermal,
    "cpu_power_limit": cpu_power_limit,
    "vram_full": vram_full,
    "ram_pressure": ram_pressure,
    "file_loading": file_loading,
    "unclear": unclear,
}

if __name__ == "__main__":
    for name, fill in SCENARIOS.items():
        rng = random.Random(name)
        lines = []
        for t in range(SECONDS):
            s = base(rng, t)
            fill(rng, t, s)
            lines.append(json.dumps(s, separators=(",", ":")))
        (HERE / f"{name}.ndjson").write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")
        print(f"wrote {name}.ndjson")
