import { describe, expect, it } from "vitest";
import { BackendError, errorText, rateLimiter } from "./errors";

describe("errorText", () => {
  it("passes the backend's own wording through", () => {
    expect(errorText("  The clips folder doesn't exist.  ")).toBe("The clips folder doesn't exist.");
  });

  it("reads errors and error-like objects", () => {
    expect(errorText(new Error("boom"))).toBe("boom");
    expect(errorText({ message: "from a plugin" })).toBe("from a plugin");
    expect(errorText(new BackendError("save_profile", "No such game.", false))).toBe("No such game.");
  });

  it("never returns nothing", () => {
    expect(errorText("")).toBe("Something went wrong.");
    expect(errorText(undefined)).toBe("Something went wrong.");
    expect(errorText(42)).toBe("42");
  });
});

describe("BackendError", () => {
  it("prints as its message alone", () => {
    expect(String(new BackendError("x", "Run a game first.", true))).toBe("Run a game first.");
  });
});

describe("rateLimiter", () => {
  it("stops a flood and recovers a minute later", () => {
    let now = 1000;
    const allow = rateLimiter(() => now);
    const passed = Array.from({ length: 30 }, () => allow()).filter(Boolean).length;
    expect(passed).toBe(20);
    now += 60_000;
    expect(allow()).toBe(true);
  });
});
