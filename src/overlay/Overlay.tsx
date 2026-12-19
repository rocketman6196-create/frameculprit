import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { FrameBatch } from "../bindings/FrameBatch";
import type { Settings } from "../bindings/Settings";
import type { Snapshot } from "../bindings/Snapshot";
import { frameSplit } from "../lib/dlss";
import { DASH, fps, sessionClock, tempShort } from "../lib/format";
import { PRESETS, SPARK_WINDOW_MS, sparkBuckets } from "./model";

const inTauri = "__TAURI_INTERNALS__" in window;

/** Recent frames for the sparkline, kept outside React state: they arrive four times a second. */
const frames = { t: [] as number[], ms: [] as number[], captureId: -1 };

function pushFrames(b: FrameBatch) {
  if (b.captureId !== frames.captureId) {
    frames.t = [];
    frames.ms = [];
    frames.captureId = b.captureId;
  }
  for (const [t, ms] of b.frames) {
    frames.t.push(t);
    frames.ms.push(ms);
  }
  const latest = frames.t[frames.t.length - 1] ?? 0;
  const keep = frames.t.findIndex((t) => t >= latest - SPARK_WINDOW_MS);
  if (keep > 0) {
    frames.t = frames.t.slice(keep);
    frames.ms = frames.ms.slice(keep);
  }
}

/** The in-game overlay. Click-through and never focused; it only ever displays. */
export function Overlay() {
  const [snapshot, setSnapshot] = useState<Snapshot | null>(null);
  const [settings, setSettings] = useState<Settings | null>(null);
  const [, setFrameTick] = useState(0);
  const rootRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const stops: (() => void)[] = [];
    let cancelled = false;
    const keep = (p: Promise<() => void>) => p.then((f) => (cancelled ? f() : stops.push(f))).catch(() => {});

    if (inTauri) {
      invoke<Settings>("get_settings").then(setSettings).catch(() => {});
      invoke<Snapshot | null>("get_snapshot").then((s) => s && setSnapshot(s)).catch(() => {});
      keep(listen<Snapshot>("overlay:telemetry", (e) => setSnapshot(e.payload)));
      keep(listen<Settings>("settings", (e) => setSettings(e.payload)));
      keep(
        listen<FrameBatch>("overlay:frames", (e) => {
          pushFrames(e.payload);
          setFrameTick((n) => n + 1);
        }),
      );
    } else {
      // Plain browser (`pnpm dev`, /overlay.html): mock data, preset from ?preset=.
      const preset = new URLSearchParams(location.search).get("preset") ?? "standard";
      import("../lib/mock").then(({ mockSettings, startMock, startMockFrames }) => {
        setSettings({ ...mockSettings, overlay: { ...mockSettings.overlay, preset: preset as Settings["overlay"]["preset"] } });
        stops.push(startMock(setSnapshot));
        stops.push(
          startMockFrames((b) => {
            pushFrames(b);
            setFrameTick((n) => n + 1);
          }),
        );
      });
    }
    return () => {
      cancelled = true;
      stops.forEach((f) => f());
    };
  }, []);

  // Tell the backend how tall the panel is, so the window fits it exactly.
  useLayoutEffect(() => {
    const el = rootRef.current;
    if (!el || !inTauri) return;
    let last = 0;
    const report = () => {
      const h = Math.ceil(el.getBoundingClientRect().height);
      if (h !== last) {
        last = h;
        invoke("overlay_resize", { height: h }).catch(() => {});
      }
    };
    const ro = new ResizeObserver(report);
    ro.observe(el);
    report();
    return () => ro.disconnect();
  }, []);

  // A game's profile can pick its own layout; the backend reports the one in use.
  const preset = snapshot?.overlay.preset ?? settings?.overlay.preset ?? "standard";
  const parts = PRESETS[preset];
  const unit = settings?.tempUnit ?? "c";
  const f = snapshot?.frames;
  const live = f?.state === "capturing" || f?.state === "paused";
  const split = live ? frameSplit(f) : null;
  const measuring = snapshot?.dlss.measuring;
  const ping = snapshot?.net.ping;
  const alert = snapshot?.alerts[0];

  const tile = (key: "cpu" | "gpu" | "ram" | "ping") => {
    switch (key) {
      case "cpu":
        return { label: "CPU", value: tempShort(snapshot?.cpu.tempC.value, unit), sub: parts.loads ? pct(snapshot?.cpu.loadPct) : null, tone: tone(snapshot?.cpu.tempStatus) };
      case "gpu":
        return { label: "GPU", value: tempShort(snapshot?.gpu?.tempC.value, unit), sub: parts.loads ? pct(snapshot?.gpu?.loadPct.value) : null, tone: tone(snapshot?.gpu?.tempStatus) };
      case "ram":
        return { label: "RAM", value: snapshot ? `${Math.round(snapshot.ram.usedPct)}%` : DASH, sub: null, tone: snapshot?.ram.pagingActive ? "warn" : "" };
      case "ping":
        return {
          label: "Ping",
          value: ping?.state === "running" && ping.pingMs != null ? `${Math.round(ping.pingMs)} ms` : DASH,
          sub: parts.loads && ping?.jitterMs != null ? `±${ping.jitterMs.toFixed(0)}` : null,
          tone: ping?.status === "hot" ? "hot" : ping?.status === "warm" ? "warn" : "",
        };
    }
  };

  return (
    <div ref={rootRef} className={`ov ${parts.solid ? "solid" : ""} ${parts.compact ? "compact" : ""}`}>
      <div className="ov-head">
        <div className="ov-fps">
          <b>{live && f?.avgFps != null ? Math.round(f.avgFps) : DASH}</b>
          <span>FPS</span>
        </div>
        <div className="ov-lows">
          {parts.lows !== "none" && (
            <div>
              1% <b>{live ? fps(f?.low1Fps) : DASH}</b>
            </div>
          )}
          {parts.lows === "both" && (
            <div>
              0.1% <b className={live && f?.low01Warn ? "warn" : ""}>{live ? fps(f?.low01Fps) : DASH}</b>
            </div>
          )}
          {parts.frameTime && (
            <div>
              <b>{live && f?.frameTimeMs != null ? f.frameTimeMs.toFixed(1) : DASH}</b> ms
            </div>
          )}
          {parts.compact && (
            <div>
              Ping <b>{ping?.state === "running" && ping.pingMs != null ? Math.round(ping.pingMs) : DASH}</b> ms
            </div>
          )}
        </div>
      </div>

      {split && (
        <div className="ov-note">
          {split.rendered} rendered + {split.generated} generated
        </div>
      )}
      {measuring && (
        <div className="ov-status">
          {measuring.countdown ? "Measuring in" : "Measuring FPS:"} <b>{Math.ceil(measuring.leftS)}</b> s
        </div>
      )}
      {alert && (
        <div className="ov-alert" role="alert">
          <b>{alert.title}</b>
          {!parts.compact && <span>{alert.body}</span>}
        </div>
      )}
      {snapshot?.clips.recording && (
        <div className="ov-status">
          <span className="rec-dot" aria-hidden="true" /> REC <b>{sessionClock(snapshot.clips.recordingS * 1000)}</b>
        </div>
      )}
      {snapshot && snapshot.clips.lastSavedMs != null && snapshot.tMs - snapshot.clips.lastSavedMs < 4000 && (
        <div className="ov-status">Clip saved</div>
      )}
      {!live && !parts.compact && <div className="ov-note">{noteFor(f?.state)}</div>}
      {parts.spark && live && <Spark />}

      {!parts.compact && parts.tiles.length > 0 && (
        <div className="ov-tiles" style={{ gridTemplateColumns: `repeat(${parts.tiles.length}, 1fr)` }}>
          {parts.tiles.map((k) => {
            const t = tile(k);
            return (
              <div key={k} className="ov-tile">
                <span>{t.label}</span>
                <b className={t.tone}>{t.value}</b>
                {t.sub && <small>{t.sub}</small>}
              </div>
            );
          })}
        </div>
      )}

      {parts.footer && live && (
        <div className="ov-foot">
          {f?.stutters ?? 0} stutters · {f?.gpuBusyPct != null ? `GPU busy ${Math.round(f.gpuBusyPct)}%` : "GPU busy —"}
        </div>
      )}
    </div>
  );
}

function Spark() {
  const latest = frames.t[frames.t.length - 1] ?? 0;
  const buckets = sparkBuckets(frames.t, frames.ms, latest);
  const vals = buckets.filter((v): v is number => v != null).sort((a, b) => a - b);
  // Scale to typical frames with headroom; spikes clip at the top, which is where they belong visually.
  const max = Math.max(4, (vals[Math.floor(vals.length * 0.9)] ?? 8) * 2);
  const w = 232;
  const h = 34;
  const step = w / (buckets.length - 1);
  let d = "";
  let pen = false;
  buckets.forEach((v, i) => {
    if (v == null) {
      pen = false;
      return;
    }
    const y = h - (Math.min(v, max) / max) * h;
    d += `${pen ? "L" : "M"}${(i * step).toFixed(1)},${y.toFixed(1)}`;
    pen = true;
  });
  return (
    <svg className="ov-spark" viewBox={`0 0 ${w} ${h}`} preserveAspectRatio="none" aria-hidden="true">
      <path d={d} />
    </svg>
  );
}

function pct(v: number | null | undefined): string | null {
  return v == null ? null : `${Math.round(v)}%`;
}

function tone(s: string | null | undefined): string {
  return s === "hot" ? "hot" : s === "warm" ? "warn" : "";
}

function noteFor(state: string | undefined): string {
  switch (state) {
    case "needsPermission":
      return "Frame timing is off";
    case "starting":
      return "Starting…";
    default:
      return "Waiting for frames";
  }
}
