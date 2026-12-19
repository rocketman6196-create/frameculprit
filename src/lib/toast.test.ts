import { describe, expect, it } from "vitest";
import { MAX_TOASTS, addToast, type Toast } from "./toast";

const t = (id: number, text: string, sticky = false, kind: Toast["kind"] = "error") => ({ id, kind, text, sticky });

describe("addToast", () => {
  it("counts a repeat instead of stacking it", () => {
    let list = addToast([], t(1, "Couldn't save"));
    list = addToast(list, t(2, "Couldn't save"));
    expect(list).toHaveLength(1);
    expect(list[0]).toMatchObject({ id: 2, count: 2 });
  });

  it("keeps the same text apart when the kind differs", () => {
    let list = addToast([], t(1, "Saved", false, "success"));
    list = addToast(list, t(2, "Saved", false, "info"));
    expect(list).toHaveLength(2);
  });

  it("drops the oldest message when the stack is full", () => {
    let list: Toast[] = [];
    for (let i = 1; i <= MAX_TOASTS + 2; i++) list = addToast(list, t(i, `m${i}`));
    expect(list.map((x) => x.text)).toEqual(["m3", "m4", "m5", "m6"]);
  });

  it("keeps sticky messages while ordinary ones can make room", () => {
    let list = addToast([], t(1, "Settings were repaired", true, "warn"));
    for (let i = 2; i <= MAX_TOASTS + 3; i++) list = addToast(list, t(i, `m${i}`));
    expect(list).toHaveLength(MAX_TOASTS);
    expect(list[0]!.text).toBe("Settings were repaired");
    expect(list[list.length - 1]!.text).toBe(`m${MAX_TOASTS + 3}`);
  });

  it("still shows the newest when everything showing is sticky", () => {
    let list: Toast[] = [];
    for (let i = 1; i <= MAX_TOASTS + 1; i++) list = addToast(list, t(i, `s${i}`, true, "warn"));
    expect(list).toHaveLength(MAX_TOASTS);
    expect(list[list.length - 1]!.text).toBe(`s${MAX_TOASTS + 1}`);
  });
});
