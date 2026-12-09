// What a text or number field's typed text means. A field keeps what you type to itself and hands over a value
// only when you leave it or press Enter, so "85" is never saved as "8" on the way.

export type NumberRule = {
  min: number;
  max: number;
  /** Whole numbers only (the default). */
  integer?: boolean;
  /** Whether an empty field means "none" (`null`). Without this an empty field keeps the old value. */
  optional?: boolean;
};

/** The field can't be read as a value; it goes back to what it showed before. */
export const INVALID = Symbol("invalid");

/** The number a field's text stands for: clamped into range, `null` for an empty optional field. */
export function parseNumber(text: string, rule: NumberRule): number | null | typeof INVALID {
  const t = text.trim().replace(",", ".");
  if (t === "") return rule.optional ? null : INVALID;
  // `Number` accepts "1e3" and "0x10"; a settings field should not.
  if (!/^-?\d+(\.\d+)?$/.test(t)) return INVALID;
  const n = Number(t);
  if (!Number.isFinite(n)) return INVALID;
  const clamped = Math.min(rule.max, Math.max(rule.min, n));
  return rule.integer === false ? clamped : Math.round(clamped);
}

/** Free text: trimmed, and `null` when empty. */
export function parseText(text: string): string | null {
  const t = text.trim();
  return t === "" ? null : t;
}
