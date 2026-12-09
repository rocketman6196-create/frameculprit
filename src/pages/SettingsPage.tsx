import { useRef } from "react";
import { AboutSection } from "../features/AboutSection";
import { AlertSettings } from "../features/AlertSettings";
import { ClipSettings } from "../features/ClipSettings";
import { GamesSettings } from "../features/GamesSettings";
import { GeneralSettings } from "../features/GeneralSettings";
import { HardwareSettings } from "../features/HardwareSettings";
import { OverlaySettings } from "../features/OverlaySettings";
import { SETTINGS_SECTIONS, nextIndex, type SettingsSection } from "../lib/nav";
import { updateSettings as update } from "../lib/settings";
import { useSettings, useStore } from "../lib/store";

const tabId = (id: SettingsSection) => `settings-tab-${id}`;
const PANEL_ID = "settings-panel";

/** Every setting, a section at a time. Changes save as you make them; a failed save says so and is undone. */
export function SettingsPage() {
  const settings = useSettings();
  const section = useStore((s) => s.settingsSection);
  const go = useStore((s) => s.go);
  const snapshot = useStore((s) => s.snapshot);
  const tabs = useRef<(HTMLButtonElement | null)[]>([]);

  return (
    <div className="settings">
      <div className="settings-nav" role="tablist" aria-label="Settings sections" aria-orientation="vertical">
        {SETTINGS_SECTIONS.map((s, i) => (
          <button
            key={s.id}
            ref={(el) => {
              tabs.current[i] = el;
            }}
            id={tabId(s.id)}
            type="button"
            role="tab"
            aria-selected={section === s.id}
            aria-controls={PANEL_ID}
            tabIndex={section === s.id ? 0 : -1}
            onClick={() => go("settings", s.id)}
            onKeyDown={(e) => {
              const to = nextIndex(e.key, i, SETTINGS_SECTIONS.length);
              if (to == null) return;
              e.preventDefault();
              go("settings", SETTINGS_SECTIONS[to].id);
              tabs.current[to]?.focus();
            }}
          >
            {s.label}
          </button>
        ))}
      </div>

      <div id={PANEL_ID} className="settings-panel" role="tabpanel" aria-labelledby={tabId(section)} tabIndex={0}>
        {section === "general" && <GeneralSettings settings={settings} update={update} />}
        {section === "hardware" && <HardwareSettings disableDriver={settings.disableDriver} env={snapshot?.env ?? null} update={update} />}
        {section === "overlay" && (
          <OverlaySettings
            overlay={settings.overlay}
            status={snapshot?.overlay ?? null}
            onChange={(overlay) => update({ overlay })}
          />
        )}
        {section === "clips" && (
          <ClipSettings clips={settings.clips} hotkeyMessage={snapshot?.clips.hotkeyMessage ?? null} onChange={(clips) => update({ clips })} />
        )}
        {section === "alerts" && <AlertSettings alerts={settings.alerts} unit={settings.tempUnit} onChange={(alerts) => update({ alerts })} />}
        {section === "games" && (
          <GamesSettings
            games={settings.customGames}
            protectedApps={settings.protectedApps}
            onGamesChange={(customGames) => update({ customGames })}
            onProtectedChange={(protectedApps) => update({ protectedApps })}
          />
        )}
        {section === "about" && (
          <AboutSection status={snapshot?.update ?? null} checkUpdates={settings.checkUpdates} onCheckUpdatesChange={(checkUpdates) => update({ checkUpdates })} />
        )}
      </div>
    </div>
  );
}
