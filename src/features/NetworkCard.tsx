import { useState } from "react";
import type { AppsView } from "../bindings/AppsView";
import type { NetView } from "../bindings/NetView";
import { updateSettings } from "../lib/settings";
import { EXPLAIN } from "../lib/explain";
import { PING_PRESETS, QUALITY, hogAction, hogText, mbps } from "../lib/net";
import { useSettings } from "../lib/store";
import { hint } from "../ui/hint";
import { Card, CardHead, Tile } from "../ui/primitives";
import { useAppCloser } from "./useAppCloser";

const DASH = "—";

/** Row 3, Pro mode: ping, jitter and loss to a server the user picked, throughput, and bandwidth hogs. */
export function NetworkCard({ net, apps, game }: { net: NetView | null; apps: AppsView | null; game: string | null }) {
  const settings = useSettings();
  const { ask, busy, failures, notice, dialog } = useAppCloser(game);
  const ping = net?.ping;
  const running = ping?.state === "running";
  const quality = ping?.status ? QUALITY[ping.status] : null;
  const pinging = ping != null && ping.state !== "off";
  const label = settings.pingLabel ?? settings.pingHost ?? "the server";

  return (
    <Card className="net-card">
      <CardHead
        label="Network"
        sub={
          pinging ? (
            <span {...hint(EXPLAIN.pingApprox)}>Ping to {label} · approximate</span>
          ) : (
            "Not pinging anything"
          )
        }
        right={<span className={`pill ${quality?.cls ?? "idle"}`}>{quality?.label ?? (pinging ? "Waiting" : "Off")}</span>}
      />

      <div className="tiles">
        <Tile label="Ping" value={running && ping?.pingMs != null ? ping.pingMs.toFixed(0) : DASH} unit="ms" caption="Round trip" explain={EXPLAIN.ping} />
        <Tile
          label="Jitter"
          value={running && ping?.jitterMs != null ? ping.jitterMs.toFixed(1) : DASH}
          unit="ms"
          caption="Ping wobble"
          tone={ping?.jitterMs != null && ping.jitterMs >= 10 ? "warn" : null}
          explain={EXPLAIN.jitter}
        />
        <Tile
          label="Packet loss"
          value={running && ping?.lossPct != null ? ping.lossPct.toFixed(ping.lossPct > 0 && ping.lossPct < 10 ? 1 : 0) : DASH}
          unit="%"
          caption="Last 60 s"
          tone={ping?.lossPct ? "warn" : null}
          explain={EXPLAIN.loss}
        />
      </div>

      {running && ping && ping.recentMs.length > 1 && <Sparkline values={ping.recentMs} />}
      {ping?.state === "failed" && <div className="note c-warn">{ping.message}</div>}
      {ping?.state === "resolving" && <div className="note">Looking up {label}…</div>}

      <ServerPicker />

      <div className="net-rates" {...hint(EXPLAIN.throughput)}>
        <span>
          ↓ <b className="mono">{mbps(net?.downMbps)}</b> Mbps
        </span>
        <span>
          ↑ <b className="mono">{mbps(net?.upMbps)}</b> Mbps
        </span>
        {net?.gameMbps != null && (
          <span className="muted">
            Game <span className="mono">{mbps(net.gameMbps)}</span> Mbps
          </span>
        )}
      </div>

      {net?.hogs.map((h) => {
        const action = hogAction(h, apps?.rows ?? [], net.perApp);
        const failure = h.key ? failures[h.key] : undefined;
        return (
          <div key={h.key ?? "unknown"} className="net-hog">
            <span className="c-warn">{hogText(h)}</span>
            {action.kind === "close" ? (
              busy.has(action.row.key) ? (
                <span className="muted">Closing…</span>
              ) : (
                <button
                  type="button"
                  className="btn small"
                  onClick={() => ask({ kind: "one", row: action.row, untilGameEnds: action.row.action === "closeUntilGameEnds" })}
                >
                  {action.row.action === "closeUntilGameEnds" ? "Close until game ends" : "Close"}
                </button>
              )
            ) : (
              action.text && <span className="muted">{action.text}</span>
            )}
            {failure && <div className="net-hog-failure c-warn">{failure.message}</div>}
          </div>
        );
      })}
      {notice && <div className="note">{notice}</div>}

      {net && net.top.length > 0 && (
        <ul className="net-top" aria-label="Apps using the network">
          {net.top.map((a) => (
            <li key={a.key}>
              <span className="name">{a.name}</span>
              <span className="mono">↓ {mbps(a.downMbps)}</span>
              <span className="mono">↑ {mbps(a.upMbps)}</span>
            </li>
          ))}
        </ul>
      )}
      {net?.perAppMessage && <div className="note">{net.perAppMessage}</div>}
      {dialog}
    </Card>
  );
}

/** Ping over the last minute; gaps are lost probes. */
function Sparkline({ values }: { values: (number | null)[] }) {
  const w = 240;
  const h = 32;
  const ok = values.filter((v): v is number => v != null);
  const max = Math.max(10, ...ok) * 1.15;
  const step = w / Math.max(1, 59);
  const x0 = w - (values.length - 1) * step;
  let d = "";
  let pen = false;
  values.forEach((v, i) => {
    if (v == null) {
      pen = false;
      return;
    }
    const x = x0 + i * step;
    const y = h - (v / max) * h;
    d += `${pen ? "L" : "M"}${x.toFixed(1)},${y.toFixed(1)}`;
    pen = true;
  });
  const lost = values.map((v, i) => (v == null ? x0 + i * step : null)).filter((x): x is number => x != null);
  return (
    <svg className="sparkline" viewBox={`0 0 ${w} ${h}`} preserveAspectRatio="none" role="img" aria-label="Ping over the last minute">
      <path d={d} fill="none" stroke="var(--accent)" strokeWidth="1.5" vectorEffect="non-scaling-stroke" />
      {lost.map((x) => (
        <line key={x} x1={x} x2={x} y1={0} y2={h} stroke="var(--hot)" strokeWidth="1" vectorEffect="non-scaling-stroke" />
      ))}
    </svg>
  );
}

/** Picks the ping target. Nothing is sent until the user chooses one. */
function ServerPicker() {
  const settings = useSettings();
  const [custom, setCustom] = useState("");
  const preset = PING_PRESETS.find((p) => p.host === settings.pingHost);
  const [mode, setMode] = useState<"list" | "custom">(settings.pingHost && !preset ? "custom" : "list");

  const choose = (host: string | null, label: string | null) => {
    updateSettings({ pingHost: host, pingLabel: label });
  };

  const groups = [...new Set(PING_PRESETS.map((p) => p.group))];
  const value = !settings.pingHost ? "" : preset ? preset.host : "__custom";

  return (
    <div className="net-picker">
      <label htmlFor="ping-server" className="tile-label">
        Server
      </label>
      <select
        id="ping-server"
        className="input"
        value={mode === "custom" ? "__custom" : value}
        onChange={(e) => {
          const v = e.target.value;
          if (v === "__custom") return setMode("custom");
          setMode("list");
          const p = PING_PRESETS.find((x) => x.host === v);
          choose(p ? p.host : null, p ? p.label : null);
        }}
      >
        <option value="">Off (send nothing)</option>
        {groups.map((g) => (
          <optgroup key={g} label={g}>
            {PING_PRESETS.filter((p) => p.group === g).map((p) => (
              <option key={p.host} value={p.host}>
                {p.label}
              </option>
            ))}
          </optgroup>
        ))}
        <option value="__custom">Your own server…</option>
      </select>
      {mode === "custom" && (
        <form
          className="game-form two"
          onSubmit={(e) => {
            e.preventDefault();
            const host = custom.trim();
            if (host) choose(host, null);
          }}
        >
          <input
            className="input"
            placeholder={settings.pingHost && !preset ? settings.pingHost : "Host name or IP address"}
            aria-label="Server to ping"
            value={custom}
            onChange={(e) => setCustom(e.target.value)}
          />
          <button type="submit" className="btn small" disabled={!custom.trim()}>
            Ping
          </button>
        </form>
      )}
    </div>
  );
}
