import type { AlertSettings as Alerts } from "../bindings/AlertSettings";
import type { TempUnit } from "../bindings/TempUnit";
import { ToggleRow } from "../ui/controls";
import { NumberField } from "../ui/fields";
import { Section } from "../ui/states";

const KINDS: { key: keyof Pick<Alerts, "throttling" | "vram" | "ram" | "temps" | "ping">; label: string }[] = [
  { key: "throttling", label: "Throttling" },
  { key: "vram", label: "VRAM full" },
  { key: "ram", label: "RAM running out" },
  { key: "temps", label: "CPU or GPU at its temperature limit" },
  { key: "ping", label: "Ping spikes and packet loss" },
];

const toUnit = (c: number, unit: TempUnit) => (unit === "f" ? Math.round((c * 9) / 5 + 32) : c);
const fromUnit = (v: number, unit: TempUnit) => (unit === "f" ? Math.round(((v - 32) * 5) / 9) : Math.round(v));

/** Settings → Alerts: what flashes in the overlay, the thresholds, and Windows notifications. */
export function AlertSettings({ alerts, unit, onChange }: { alerts: Alerts; unit: TempUnit; onChange: (a: Alerts) => void }) {
  const set = (patch: Partial<Alerts>) => onChange({ ...alerts, ...patch });
  const sym = unit === "f" ? "°F" : "°C";
  const temp = (field: "cpuMaxC" | "gpuMaxC", label: string) => (
    <label className="threshold">
      <span>{label}</span>
      <NumberField
        min={toUnit(50, unit)}
        max={toUnit(110, unit)}
        optional
        placeholder="Auto"
        value={alerts[field] != null ? toUnit(alerts[field], unit) : null}
        onCommit={(v) => set({ [field]: v != null ? fromUnit(v, unit) : null })}
      />
      <span className="muted">{sym}</span>
    </label>
  );

  return (
    <>
      <Section title="Alerts">
        <ToggleRow title="Flash alerts in the overlay" checked={alerts.enabled} onChange={(enabled) => set({ enabled })}>
          While you play, a line appears in the overlay for a few seconds when something starts costing frames. Each
          alert waits until the problem has lasted a few seconds, then stays quiet for 5 minutes.
        </ToggleRow>
      </Section>

      {alerts.enabled && (
        <>
          <Section title="Which alerts">
            <div className="check-list" role="group" aria-label="Which alerts">
              {KINDS.map((k) => (
                <label key={k.key}>
                  <input type="checkbox" checked={alerts[k.key]} onChange={() => set({ [k.key]: !alerts[k.key] })} />
                  {k.label}
                </label>
              ))}
            </div>
          </Section>

          <Section title="Alert at" about="Leave a temperature empty for Auto: CPU 5° under its limit, GPU at its limit. A value saves when you leave the field or press Enter.">
            <div className="thresholds">
              {temp("cpuMaxC", "CPU")}
              {temp("gpuMaxC", "GPU")}
              <label className="threshold">
                <span>Ping</span>
                <NumberField min={30} max={1000} value={alerts.pingMaxMs} onCommit={(v) => v != null && set({ pingMaxMs: v })} />
                <span className="muted">ms</span>
              </label>
            </div>
          </Section>

          <Section title="Windows notifications">
            <ToggleRow title="Also show a Windows notification" checked={alerts.notify} onChange={(notify) => set({ notify })}>
              Windows holds notifications back while a game is fullscreen; you'll see them when you alt-tab.
            </ToggleRow>
          </Section>
        </>
      )}
    </>
  );
}
