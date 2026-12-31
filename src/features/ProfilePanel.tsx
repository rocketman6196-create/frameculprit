import { useEffect, useId, useState } from "react";
import type { DriverCapStatus } from "../bindings/DriverCapStatus";
import type { FanSet } from "../bindings/FanSet";
import type { OverlayPreset } from "../bindings/OverlayPreset";
import type { PowerPlan } from "../bindings/PowerPlan";
import type { Profile } from "../bindings/Profile";
import { DEFAULT, profileToEdit, withApp } from "../lib/profile";
import { driverCapStatus, getProfiles, listPowerPlans, runningApps, saveProfile, setDriverCap } from "../lib/backend";
import { useStore } from "../lib/store";
import { PRESET_LABEL } from "../overlay/model";
import { SidePanel } from "../ui/SidePanel";
import { ChipListEditor, Select, ToggleRow } from "../ui/controls";
import { NumberField } from "../ui/fields";
import { ErrorState, Skeleton } from "../ui/states";
import { errorText } from "../lib/errors";

const NO_SETS: FanSet[] = [];

/** What happens when a game starts: apps to close, priorities, power plan, overlay layout and FPS cap. */
export function ProfilePanel({ gameExe, gameName }: { gameExe: string | null; gameName: string | null }) {
  const target = useStore((s) => s.profileFor);
  const setTarget = useStore((s) => s.setProfileFor);
  const edit = useStore((s) => s.profileEdit);
  const fanSets = useStore((s) => (s.snapshot?.tuning.enabled ? s.snapshot.tuning.fanSets : NO_SETS));
  const [profiles, setProfiles] = useState<Profile[]>([]);
  const [draft, setDraft] = useState<Profile | null>(null);
  const [plans, setPlans] = useState<PowerPlan[]>([]);
  const [apps, setApps] = useState<string[]>([]);
  const [saved, setSaved] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [cap, setCap] = useState<DriverCapStatus | null>(null);
  /** Why the driver couldn't be asked about this game's cap; `null` while asking or once it answered. */
  const [capError, setCapError] = useState<string | null>(null);
  /** Why the stored profiles couldn't be read. Nothing can be saved then: an empty form would replace them. */
  const [loadError, setLoadError] = useState<string | null>(null);
  const [attempt, setAttempt] = useState(0);
  const listId = useId();

  // Whether the driver can cap this game (NVIDIA), and the cap it applies now.
  useEffect(() => {
    setCap(null);
    setCapError(null);
    if (target == null || target === DEFAULT) return;
    let live = true;
    driverCapStatus(target)
      .then((c) => live && setCap(c))
      .catch((e) => live && setCapError(errorText(e)));
    return () => {
      live = false;
    };
  }, [target, attempt]);

  useEffect(() => {
    if (target == null) return;
    let live = true;
    setSaved(null);
    setDraft(null);
    setLoadError(null);
    // The stored profiles are what must not be lost. The power plans and the list of running apps only fill in
    // choices, so the editor still opens without them.
    Promise.all([getProfiles(), listPowerPlans().catch(() => [] as PowerPlan[]), runningApps().catch(() => [] as string[])])
      .then(([p, pl, a]) => {
        if (!live) return;
        setProfiles(p);
        setPlans(pl);
        setApps(a);
        const start = profileToEdit(p, target);
        setDraft(edit?.gameExe === target ? withApp(start, edit.app, edit.action) : start);
      })
      .catch((e) => live && setLoadError(errorText(e)));
    return () => {
      live = false;
    };
  }, [target, edit, attempt]);

  if (target == null) return null;
  const close = () => setTarget(null);
  if (!draft) {
    return (
      <SidePanel title="Game profile" onClose={close}>
        {loadError ? (
          <ErrorState title="Your profiles couldn't be loaded" error={`Nothing can be edited or saved right now. ${loadError}`} onRetry={() => setAttempt((n) => n + 1)} />
        ) : (
          <Skeleton rows={5} label="Loading profiles…" />
        )}
      </SidePanel>
    );
  }

  const name = (exe: string) => (exe === DEFAULT ? "Default" : exe === gameExe ? (gameName ?? exe) : exe === edit?.gameExe ? edit.gameName : exe);
  const choices = [...new Set([DEFAULT, target, ...(gameExe ? [gameExe] : []), ...profiles.map((p) => p.gameExe)])];
  const isNew = !profiles.some((p) => p.gameExe === target);
  const set = (patch: Partial<Profile>) => {
    setDraft({ ...draft, ...patch });
    setSaved(null);
  };
  const save = () => {
    const before = profiles.find((x) => x.gameExe === draft.gameExe);
    const wantedBefore = before?.driverCap ? before.fpsCap : null;
    setSaving(true);
    saveProfile(draft)
      .then(async (p) => {
        setDraft(p);
        setProfiles((all) => [...all.filter((x) => x.gameExe !== p.gameExe), p]);
        let text = "Saved. It applies the next time the game starts.";
        // The driver keeps its own copy of the cap; change it only when it changed here.
        const wanted = p.driverCap ? p.fpsCap : null;
        if (wanted !== wantedBefore && p.gameExe !== DEFAULT) {
          setSaved("Saved. Setting the cap in the graphics driver…");
          try {
            text = `Saved. ${await setDriverCap(p.gameExe, wanted)}`;
          } catch (e) {
            text = `Saved, but the driver cap wasn't changed: ${errorText(e)}`;
          }
          driverCapStatus(p.gameExe)
            .then((c) => {
              setCap(c);
              setCapError(null);
            })
            .catch((e) => setCapError(errorText(e)));
        }
        setSaved(text);
      })
      .catch((e) => setSaved(`Not saved. ${errorText(e)}`))
      .finally(() => setSaving(false));
  };

  const group = (label: string, help: string, items: string[], onChange: (items: string[]) => void) => (
    <section>
      <h3 className="label">{label}</h3>
      <p>{help}</p>
      <ChipListEditor items={items} onChange={onChange} label={label} placeholder="Process, e.g. Spotify.exe" suggestionsId={listId} />
    </section>
  );

  return (
    <SidePanel
      title="Game profile"
      onClose={close}
      footer={
        <>
          <button type="button" className="btn primary" disabled={saving} onClick={save}>
            {saving ? "Saving…" : "Save profile"}
          </button>
          {saved && (
            <span className="muted" role="status">
              {saved}
            </span>
          )}
        </>
      }
    >
      <section>
        <Select aria-label="Profile" value={target} onChange={(e) => setTarget(e.target.value)}>
          {choices.map((exe) => (
            <option key={exe} value={exe}>
              {exe === DEFAULT ? "Default (games without their own profile)" : name(exe)}
            </option>
          ))}
        </Select>
        <p>
          When {draft.gameExe === DEFAULT ? "a game without its own profile" : name(draft.gameExe)} starts, FrameCulprit does
          the following without asking each time, and undoes all of it when the game ends. Protected apps are never
          closed.
        </p>
        {edit?.gameExe === target && saved == null && (
          <p role="note">
            {edit.action === "lower" ? `${edit.app} is filled in under Lower their priority.` : `${edit.app} is filled in under Close until the game ends.`} Nothing
            changes until you press Save profile.
          </p>
        )}
        {isNew && target !== DEFAULT && profiles.some((p) => p.gameExe === DEFAULT) && (
          <p className="muted">This game has no profile of its own yet, so this starts as a copy of Default.</p>
        )}
      </section>

      <datalist id={listId}>
        {apps.map((a) => (
          <option key={a} value={a} />
        ))}
      </datalist>

      {group("Close these apps", "Asked to exit the way Windows does at sign-out, so they can save first.", draft.closeApps, (closeApps) => set({ closeApps }))}
      {group(
        "Close until the game ends",
        "For sync apps like OneDrive: closed at the start and reopened when the game exits.",
        draft.closeUntilEnd,
        (closeUntilEnd) => set({ closeUntilEnd }),
      )}
      {group(
        "Lower their priority",
        "They keep running, but Windows gives the game the CPU first. Never applied to the game itself.",
        draft.lowerPriority,
        (lowerPriority) => set({ lowerPriority }),
      )}

      <section>
        <label className="label" htmlFor={`${listId}-plan`}>
          Power plan
        </label>
        <Select id={`${listId}-plan`} value={draft.powerPlan ?? ""} onChange={(e) => set({ powerPlan: e.target.value || null })}>
          <option value="">Don't change</option>
          {plans.map((p) => (
            <option key={p.guid} value={p.guid}>
              {p.name}
              {p.active ? " (current)" : ""}
            </option>
          ))}
        </Select>
        <p>The previous plan comes back when the game ends, even if FrameCulprit crashes in between.</p>
      </section>

      <section>
        <label className="label" htmlFor={`${listId}-overlay`}>
          Overlay layout
        </label>
        <Select id={`${listId}-overlay`} value={draft.overlayPreset ?? ""} onChange={(e) => set({ overlayPreset: (e.target.value || null) as OverlayPreset | null })}>
          <option value="">Same as Settings</option>
          {(Object.keys(PRESET_LABEL) as OverlayPreset[]).map((p) => (
            <option key={p} value={p}>
              {PRESET_LABEL[p]}
            </option>
          ))}
        </Select>
      </section>

      {fanSets.length > 1 && (
        <section>
          <label className="label" htmlFor={`${listId}-fans`}>
            Fan set
          </label>
          <Select id={`${listId}-fans`} value={draft.fanSet ?? ""} onChange={(e) => set({ fanSet: e.target.value || null })}>
            <option value="">Same as Tuning</option>
            {fanSets.map((s) => (
              <option key={s.name} value={s.name}>
                {s.name}
              </option>
            ))}
          </Select>
          <p>While this game runs, the fans follow this set (Tuning, when FrameCulprit controls the fans).</p>
        </section>
      )}

      <section>
        <label className="label" htmlFor={`${listId}-cap`}>
          FPS cap
        </label>
        <NumberField id={`${listId}-cap`} min={20} max={1000} optional placeholder="None" value={draft.fpsCap} onCommit={(fpsCap) => set({ fpsCap, driverCap: fpsCap == null ? false : draft.driverCap })} />
        <p>The cap you want for this game. FrameCulprit reminds you when the game isn't holding it, and uses it in the bottleneck check.</p>
        {target !== DEFAULT && (
          <>
            <ToggleRow
              title="Set this cap in the graphics driver"
              checked={draft.driverCap}
              disabled={!cap?.supported || (draft.fpsCap == null && !draft.driverCap)}
              onChange={(driverCap) => set({ driverCap })}
            >
              {cap?.supported
                ? "The NVIDIA driver enforces it, like Max Frame Rate in NVIDIA Control Panel, with nothing added to the game. It stays set until you turn this off. Windows may ask for admin once."
                : capError
                  ? `The graphics driver couldn't be asked: ${capError}`
                  : (cap?.message ?? "Checking the graphics driver…")}
            </ToggleRow>
            {cap?.supported && (
              <p className="muted">{cap.current != null ? `The driver caps this game at ${cap.current} FPS now.` : "The driver has no cap for this game now."}</p>
            )}
          </>
        )}
      </section>
    </SidePanel>
  );
}
