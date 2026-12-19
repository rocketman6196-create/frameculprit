import type { Corner } from "../bindings/Corner";
import type { OverlaySettings as Overlay } from "../bindings/OverlaySettings";
import type { OverlayStatus } from "../bindings/OverlayStatus";
import { PRESET_LABEL } from "../overlay/model";
import { HotkeyButton } from "../ui/HotkeyButton";
import { Segmented, ToggleRow } from "../ui/controls";
import { Section } from "../ui/states";

const CORNERS: { value: Corner; label: string }[] = [
  { value: "topLeft", label: "Top left" },
  { value: "topRight", label: "Top right" },
  { value: "bottomLeft", label: "Bottom left" },
  { value: "bottomRight", label: "Bottom right" },
];

const PRESET_TEXT: Record<Overlay["preset"], string> = {
  standard: "FPS, 1% and 0.1% lows, a frame-time sparkline, and CPU °, GPU °, RAM % and ping.",
  esportsMinimal: "Just FPS, 1% low and ping, as small as it gets.",
  streamer: "Big numbers on a solid panel that stays readable on stream: FPS, 1% low, sparkline, CPU ° and GPU °.",
  benchmarkNerd: "Everything: lows, frame time, sparkline, temperatures with loads, RAM, ping with jitter, stutters.",
};

/** Settings → Overlay: the small panel over the game. */
export function OverlaySettings({
  overlay,
  status,
  onChange,
}: {
  overlay: Overlay;
  status: OverlayStatus | null;
  onChange: (o: Overlay) => void;
}) {
  const set = (patch: Partial<Overlay>) => onChange({ ...overlay, ...patch });

  return (
    <>
      <Section title="In-game overlay">
        <ToggleRow title="Show the overlay while a game runs" checked={overlay.enabled} onChange={(enabled) => set({ enabled })}>
          A small panel over the game. It's drawn on top and never touches the game, so it works in borderless and
          windowed modes. A game in exclusive fullscreen draws over everything: switch it to borderless to see the
          overlay.{" "}
          {status?.widgetInstalled
            ? "The FrameCulprit widget in Xbox Game Bar (Win+G) shows the same numbers there."
            : "A FrameCulprit widget for Xbox Game Bar is built for that case, but it isn't in the Microsoft Store yet."}
        </ToggleRow>
      </Section>

      <Section title="Layout" about={PRESET_TEXT[overlay.preset]}>
        <Segmented
          label="Overlay layout"
          value={overlay.preset}
          onChange={(preset) => set({ preset })}
          options={(Object.keys(PRESET_LABEL) as Overlay["preset"][]).map((p) => ({ value: p, label: PRESET_LABEL[p].split(" ")[0] ?? PRESET_LABEL[p] }))}
        />
      </Section>

      <Section title="Corner">
        <div className="corner-grid" role="group" aria-label="Overlay corner">
          {CORNERS.map((c) => (
            <button key={c.value} type="button" aria-pressed={overlay.corner === c.value} onClick={() => set({ corner: c.value })}>
              {c.label}
            </button>
          ))}
        </div>
      </Section>

      <Section title="Hotkey" about="Switches between the overlay and the full panel.">
        <HotkeyButton value={overlay.hotkey} label="Overlay hotkey" onChange={(hotkey) => set({ hotkey })} />
        {status?.hotkeyMessage ? (
          <p className="c-warn" role="alert">
            {status.hotkeyMessage}
          </p>
        ) : (
          <p className="muted">While FrameCulprit runs, {overlay.hotkey} goes to FrameCulprit instead of other apps.</p>
        )}
      </Section>
    </>
  );
}
