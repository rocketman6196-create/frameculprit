type KeyLike = Pick<KeyboardEvent, "code" | "ctrlKey" | "altKey" | "shiftKey" | "metaKey">;

const NAMED = new Set(["Home", "End", "Insert", "Delete", "PageUp", "PageDown", "Pause", "ScrollLock"]);

/**
 * Turns a key press into hotkey text ("Ctrl+Shift+F9"), matching what the backend accepts, or `null` while only
 * modifiers are held or the key can't be used. Uses the physical key, so it works on any keyboard layout.
 */
export function hotkeyFromEvent(e: KeyLike): string | null {
  let key: string | null = null;
  if (/^Key[A-Z]$/.test(e.code)) key = e.code.slice(3);
  else if (/^Digit[0-9]$/.test(e.code)) key = e.code.slice(5);
  else if (/^F([1-9]|1[0-9]|2[0-4])$/.test(e.code)) key = e.code;
  else if (NAMED.has(e.code)) key = e.code;
  if (!key || e.metaKey) return null;

  const mods = [e.ctrlKey && "Ctrl", e.altKey && "Alt", e.shiftKey && "Shift"].filter(Boolean);
  const aloneOk = key.length > 1; // F-keys and named keys may be used without a modifier
  if (mods.length === 0 && !aloneOk) return null;
  return [...mods, key].join("+");
}
