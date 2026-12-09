import { describe, expect, it } from "vitest";
import type { AppRow } from "../bindings/AppRow";
import { PING_PRESETS, hogAction, hogText, mbps } from "./net";

const row = (key: string, action: AppRow["action"], protection: AppRow["protection"] = null): AppRow => ({
  key,
  name: key === "steam.exe" ? "Steam" : "Microsoft OneDrive",
  exe: key,
  processes: 1,
  cpuPct: 1,
  gpuPct: 0,
  ramMb: 100,
  impact: "medium",
  reason: "",
  action,
  protection,
  bulkSafe: false,
});

describe("network panel", () => {
  it("formats rates", () => {
    expect(mbps(0.84)).toBe("0.8");
    expect(mbps(38.4)).toBe("38");
    expect(mbps(null)).toBe("—");
    expect(hogText({ key: "onedrive.exe", name: "OneDrive", uploading: true, mbps: 38.4 })).toBe("OneDrive is uploading at 38 Mbps");
    expect(hogText({ key: null, name: "Something", uploading: false, mbps: 45 })).toBe("Something is downloading at 45 Mbps");
  });

  it("offers the same actions as the apps table", () => {
    const rows = [row("onedrive.exe", "closeUntilGameEnds"), row("steam.exe", "protected", "launcher"), row("discord.exe", "protected", "chat")];
    const hog = (key: string | null) => ({ key, name: "x", uploading: true, mbps: 20 });
    expect(hogAction(hog("onedrive.exe"), rows, true)).toEqual({ kind: "close", row: rows[0] });
    expect(hogAction(hog("steam.exe"), rows, true)).toEqual({ kind: "advice", text: "Pause the download in Steam." });
    expect(hogAction(hog("discord.exe"), rows, true)).toEqual({ kind: "none", text: "Protected." });
    expect(hogAction(hog(null), rows, false)).toEqual({ kind: "none", text: "Run as admin to see which app." });
    expect(hogAction(hog("gone.exe"), rows, true)).toEqual({ kind: "none", text: null });
  });

  it("has unique, valid preset hosts", () => {
    const hosts = PING_PRESETS.map((p) => p.host);
    expect(new Set(hosts).size).toBe(hosts.length);
    expect(hosts.every((h) => /^[a-z0-9.-]+$/.test(h))).toBe(true);
  });
});
