import { describe, expect, it } from "vitest";
import type { SetupCheck } from "../bindings/SetupCheck";
import { groupChecks, setupSummary } from "./setup";

const check = (id: string, status: SetupCheck["status"]): SetupCheck => ({
  id,
  area: "Display",
  status,
  title: id,
  detail: "",
  fix: null,
  page: null,
});

describe("PC check", () => {
  it("groups checks in order and drops empty groups", () => {
    const groups = groupChecks([check("a", "ok"), check("b", "problem"), check("c", "ok"), check("d", "tip")]);
    expect(groups.map((g) => g.heading)).toEqual(["Needs fixing", "Worth trying", "Looks good"]);
    expect(groups[2]!.checks.map((c) => c.id)).toEqual(["a", "c"]);
  });

  it("summarises", () => {
    expect(setupSummary({ problems: 2, tips: 3 })).toBe("2 to fix · 3 worth trying");
    expect(setupSummary({ problems: 0, tips: 1 })).toBe("1 worth trying");
    expect(setupSummary({ problems: 0, tips: 0 })).toBe("Nothing to fix");
  });
});
