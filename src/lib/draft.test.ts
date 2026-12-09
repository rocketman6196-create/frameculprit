import { describe, expect, it } from "vitest";
import { INVALID, parseNumber, parseText } from "./draft";

describe("parseNumber", () => {
  const temp = { min: 50, max: 110, optional: true };

  it("reads a whole number", () => {
    expect(parseNumber("85", temp)).toBe(85);
    expect(parseNumber(" 85 ", temp)).toBe(85);
  });

  it("clamps into the allowed range instead of refusing", () => {
    expect(parseNumber("8", temp)).toBe(50);
    expect(parseNumber("400", temp)).toBe(110);
  });

  it("treats an empty optional field as none", () => {
    expect(parseNumber("", temp)).toBeNull();
    expect(parseNumber("   ", temp)).toBeNull();
  });

  it("keeps the old value when a required field is emptied", () => {
    expect(parseNumber("", { min: 1, max: 10 })).toBe(INVALID);
  });

  it("rejects text that isn't a plain number", () => {
    for (const bad of ["abc", "1e3", "0x10", "12px", "--5", "Infinity"]) expect(parseNumber(bad, temp)).toBe(INVALID);
  });

  it("rounds unless fractions are allowed, and accepts a decimal comma", () => {
    expect(parseNumber("59.6", temp)).toBe(60);
    expect(parseNumber("1,5", { min: 0, max: 10, integer: false })).toBe(1.5);
  });
});

describe("parseText", () => {
  it("trims, and turns nothing into null", () => {
    expect(parseText("  D:\\Clips  ")).toBe("D:\\Clips");
    expect(parseText("   ")).toBeNull();
  });
});
