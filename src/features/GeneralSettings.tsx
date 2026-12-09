import type { Settings } from "../bindings/Settings";
import { ACCENTS } from "../lib/accents";
import { Segmented, ToggleRow } from "../ui/controls";
import { Section } from "../ui/states";

/** Settings → General: units, the accent colour, starting with Windows and session logs. */
export function GeneralSettings({ settings, update }: { settings: Settings; update: (patch: Partial<Settings>) => void }) {
  return (
    <>
      <Section title="Temperature unit">
        <Segmented
          label="Temperature unit"
          value={settings.tempUnit}
          onChange={(tempUnit) => update({ tempUnit })}
          options={[
            { value: "c", label: "°C" },
            { value: "f", label: "°F" },
          ]}
        />
      </Section>

      <Section title="Accent colour" about="Used for live data and the things you can press. Warnings and critical states keep their own colours.">
        <div className="swatches" role="group" aria-label="Accent colour">
          {ACCENTS.map((a) => {
            const chosen = settings.accent.toUpperCase() === a.value.toUpperCase();
            return (
              <button key={a.value} type="button" className="swatch" aria-pressed={chosen} onClick={() => update({ accent: a.value })}>
                <i style={{ background: a.value }} />
                {a.name}
              </button>
            );
          })}
        </div>
      </Section>

      <Section title="Start-up">
        <ToggleRow title="Start with Windows" checked={settings.startWithWindows} onChange={(startWithWindows) => update({ startWithWindows })}>
          Opens minimised on the taskbar when you sign in, so it's ready before your first game. It starts without admin
          rights: CPU temperature needs "Restart as admin" each time.
        </ToggleRow>
      </Section>

      <Section title="Session logs">
        <ToggleRow
          title="Save every session's sensors to CSV"
          checked={settings.logSessionsCsv}
          onChange={(logSessionsCsv) => update({ logSessionsCsv })}
        >
          One row a second (FPS, loads, clocks, temperatures, power, memory, ping) in Documents\FrameCulprit\Sessions.
        </ToggleRow>
      </Section>
    </>
  );
}
