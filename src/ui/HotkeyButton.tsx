import { useEffect, useState } from "react";
import { hotkeyFromEvent } from "../lib/hotkey";

/** Click, then press a key combination; Esc cancels. */
export function HotkeyButton({ value, label, onChange }: { value: string; label: string; onChange: (hotkey: string) => void }) {
  const [capturing, setCapturing] = useState(false);

  useEffect(() => {
    if (!capturing) return;
    const onKey = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      if (e.code === "Escape") return setCapturing(false);
      const hk = hotkeyFromEvent(e);
      if (hk) {
        setCapturing(false);
        onChange(hk);
      }
    };
    // Capture phase, so the drawer's own Escape handler doesn't close Settings mid-recording.
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  });

  return (
    <button type="button" aria-label={label} className={`btn hotkey ${capturing ? "recording" : ""}`} onClick={() => setCapturing(!capturing)}>
      {capturing ? "Press the keys… (Esc to cancel)" : value}
    </button>
  );
}
