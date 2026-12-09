import { describe, expect, it } from "vitest";
import type { UpdateStatus } from "../bindings/UpdateStatus";
import { updateText } from "./update";

const base: UpdateStatus = {
  state: "idle",
  current: "1.0.0",
  version: null,
  notes: null,
  progressPct: null,
  message: null,
  checkedMs: null,
};

describe("updateText", () => {
  it("describes each state", () => {
    expect(updateText(base, 0)).toBe("Not checked yet");
    expect(updateText({ ...base, state: "downloading", version: "1.0.1", progressPct: 42.4 }, 0)).toBe("Downloading 1.0.1 (42%)");
    expect(updateText({ ...base, state: "ready", version: "1.0.1" }, 0)).toBe("1.0.1 is ready");
    expect(updateText({ ...base, state: "error", message: "No release has been published yet." }, 0)).toBe(
      "No release has been published yet.",
    );
  });

  it("says when it last checked", () => {
    const s = { ...base, state: "upToDate" as const, checkedMs: 0 };
    expect(updateText(s, 30_000)).toBe("Up to date · checked just now");
    expect(updateText(s, 5 * 60_000)).toBe("Up to date · checked 5 min ago");
    expect(updateText(s, 3 * 3_600_000)).toBe("Up to date · checked 3 h ago");
  });
});
