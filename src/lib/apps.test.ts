import { describe, expect, it } from "vitest";
import type { AppRow } from "../bindings/AppRow";
import { closedSummary, confirmCopy, cpuText, gpuText, ramText } from "./apps";

const row = (name: string, action: AppRow["action"] = "close"): AppRow => ({
  key: name.toLowerCase(),
  name,
  exe: `${name}.exe`,
  processes: 1,
  cpuPct: 1,
  gpuPct: 0,
  ramMb: 100,
  impact: "medium",
  reason: "",
  action,
  protection: null,
  bulkSafe: true,
});

describe("number formatting", () => {
  it("formats usage", () => {
    expect(cpuText(0.04)).toBe("0");
    expect(cpuText(3.456)).toBe("3.5");
    expect(cpuText(12.6)).toBe("13");
    expect(gpuText(null)).toBe("—");
    expect(gpuText(7.4)).toBe("7");
    expect(ramText(640.4)).toBe("640 MB");
    expect(ramText(1638)).toBe("1.6 GB");
  });
});

describe("confirmations", () => {
  it("explains what each close does", () => {
    expect(confirmCopy({ kind: "one", row: row("Spotify"), untilGameEnds: false }, "CS2").title).toBe("Close Spotify?");
    const sync = confirmCopy({ kind: "one", row: row("OneDrive", "closeUntilGameEnds"), untilGameEnds: true }, "CS2");
    expect(sync.body).toContain("reopens it when CS2 exits");
    const force = confirmCopy({ kind: "force", row: row("Spotify") }, null);
    expect(force.danger).toBe(true);
    expect(force.body).toContain("anything unsaved in it is lost");
  });

  it("lists sync apps that will come back in a bulk close", () => {
    const c = confirmCopy({ kind: "bulk", rows: [row("Chrome"), row("OneDrive", "closeUntilGameEnds")] }, "VALORANT");
    expect(c.title).toBe("Close 2 apps?");
    expect(c.body).toContain("OneDrive will reopen when VALORANT exits.");
    expect(c.action).toBe("Close 2");
  });

  it("summarises what closed", () => {
    expect(closedSummary([])).toBeNull();
    expect(closedSummary(["Spotify", "OneDrive"])).toBe("Closed Spotify and OneDrive.");
    expect(closedSummary(["A", "B", "C"])).toBe("Closed A, B and C.");
  });
});
