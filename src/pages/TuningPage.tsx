import { useEffect, useRef, useState } from "react";
import type { FanMode } from "../bindings/FanMode";
import type { FanSetting } from "../bindings/FanSetting";
import type { FanView } from "../bindings/FanView";
import type { TempSource } from "../bindings/TempSource";
import type { TempUnit } from "../bindings/TempUnit";
import type { TuningStatus } from "../bindings/TuningStatus";
import {
  relaunchAsAdmin,
  tuningApply,
  tuningDeleteSet,
  tuningDismissNotice,
  tuningOptions,
  tuningReset,
} from "../lib/backend";
import { tempShort, toUnit, unitSymbol } from "../lib/format";
import { settingsFromBackend } from "../lib/settings";
import { useSettings, useStore } from "../lib/store";
import { CRITICAL_C, SOURCE_LABEL, baseline, defaultCritical, defaultCurve, mhz, newSetName, offsetRange, sameDraft, type Draft } from "../lib/tuning";
import { FanCurveEditor } from "../features/FanCurveEditor";
import { errorText, reported } from "../lib/errors";
import { Range, Segmented, Select, ToggleRow } from "../ui/controls";
import { NumberField } from "../ui/fields";
import { Skeleton } from "../ui/states";

/** Fan curves and the graphics card's power limit and clock offsets. Every change asks "Keep these settings?". */
export function TuningPage() {
  const tuning = useStore((s) => s.snapshot?.tuning ?? null);
  const unit = useSettings().tempUnit;
  // `null` follows what's running; an edit makes a copy until it's applied or discarded.
  const [draft, setDraft] = useState<Draft | null>(null);
  const [setName, setSetName] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  // What was last tried: if it's reverted rather than kept, it comes back as an unapplied draft to adjust.
  const tried = useRef<Draft | null>(null);
  const counting = tuning?.keepS != null;
  const wasCounting = useRef(counting);

  useEffect(() => {
    if (wasCounting.current && !counting && tried.current && tuning) {
      const now = baseline(tuning, tried.current.set.name);
      if (!sameDraft(now, tried.current)) setDraft(tried.current);
      tried.current = null;
    }
    wasCounting.current = counting;
  }, [counting, tuning]);

  if (!tuning) return <Skeleton rows={5} tall label="Waiting for the first readings…" />;

  const base = baseline(tuning, setName ?? undefined);
  const d = draft ?? base;
  const dirty = !sameDraft(d, base);
  const ready = tuning.state === "ready";
  const edit = (patch: Partial<Draft>) => setDraft({ ...d, ...patch });

  const run = (p: Promise<unknown>, after?: () => void) => {
    setBusy(true);
    setError(null);
    p.then(() => after?.())
      .catch((e) => setError(errorText(e)))
      .finally(() => setBusy(false));
  };
  const apply = () =>
    run(tuningApply(d.gpu, d.fansOn, d.set), () => {
      tried.current = d;
      setSetName(d.set.name);
      setDraft(null);
    });
  const problem = error ?? tuning.error;

  return (
    <>
      <div className="tune-status">
        <span className={`pill ${tuning.custom ? "warm" : "idle"}`}>{tuning.custom ? "Custom" : "Stock"}</span>
        <span className="grow muted">
          {tuning.custom ? "FrameCulprit is changing your hardware's settings." : "Everything runs as it would without FrameCulprit."}
        </span>
        <button type="button" className="btn small" disabled={busy || !tuning.enabled} onClick={() => run(tuningReset().then(settingsFromBackend), () => setDraft(null))}>
          Reset to stock
        </button>
      </div>

      {tuning.notice && (
        <div className="banner" role="status">
          <div className="grow">{tuning.notice}</div>
          <button type="button" className="btn small" onClick={() => tuningDismissNotice().catch(reported)}>
            OK
          </button>
        </div>
      )}
      {problem && (
        <p className="c-warn" role="alert">
          {problem}
        </p>
      )}

      <section className="section">
        <ToggleRow
          title="Tuning"
          checked={tuning.enabled}
          disabled={busy}
          onChange={(on) => run(tuningOptions(on, tuning.applyAtStart).then(settingsFromBackend))}
        >
          Lets FrameCulprit set your graphics card's power limit, clock offsets and fan speeds through NVIDIA's own driver
          interface, and case fans through the motherboard's fan controller. Wrong values can make games crash, so
          every change waits 15 s for you to keep it. Everything goes back to stock when FrameCulprit closes. Off by
          default.
        </ToggleRow>
      </section>

      {tuning.enabled && tuning.state === "needsAdmin" && (
        <div className="banner" role="status">
          <div className="grow">
            <strong>Needs administrator.</strong> Windows only lets an administrator change these settings. You can look
            around; nothing is written.
          </div>
          <button type="button" className="btn small primary" onClick={() => relaunchAsAdmin().catch(reported)}>
            Restart as admin
          </button>
        </div>
      )}
      {tuning.enabled && tuning.state === "starting" && (
        <p className="muted" role="status">
          Asking the sensor helper what it can control…
        </p>
      )}
      {tuning.enabled && tuning.message && <p className="muted">{tuning.message}</p>}

      {tuning.enabled && (
        <>
          <div className="tune-columns">
            <GpuSection t={tuning} d={d} edit={edit} disabled={!ready} />
            {tuning.fans.length > 0 && (
              <FanSection
                t={tuning}
                d={d}
                edit={edit}
                unit={unit}
                disabled={!ready}
                busy={busy}
                pickSet={(name) => {
                  setSetName(name);
                  setDraft(null);
                }}
                deleteSet={(name) =>
                  run(tuningDeleteSet(name).then(settingsFromBackend), () => {
                    setSetName(null);
                    setDraft(null);
                  })
                }
              />
            )}
          </div>

          <section className="section">
            <h2 className="label">When FrameCulprit starts</h2>
            <ToggleRow
              title="Apply these settings"
              checked={tuning.applyAtStart}
              disabled={busy}
              onChange={(on) => run(tuningOptions(true, on).then(settingsFromBackend))}
            >
              {tuning.applyAtStart && !tuning.proven
                ? "On, from the first start after your current settings have run a whole session without a crash or a driver reset."
                : "Only settings that have run a whole session without a crash or a driver reset are applied at start, and only when FrameCulprit runs as administrator."}
            </ToggleRow>
          </section>

          {dirty && (
            <div className="apply-bar" role="region" aria-label="Unapplied changes">
              <span className="grow">You'll have 15 s to keep the changes.</span>
              <button type="button" className="btn small" disabled={busy} onClick={() => setDraft(null)}>
                Discard
              </button>
              <button type="button" className="btn small primary" disabled={busy || !ready} onClick={apply}>
                {busy ? "Applying…" : "Apply"}
              </button>
            </div>
          )}
        </>
      )}
    </>
  );
}

type SectionProps = { t: TuningStatus; d: Draft; edit: (patch: Partial<Draft>) => void; disabled: boolean };

function GpuSection({ t, d, edit, disabled }: SectionProps) {
  if (!t.gpu) {
    return t.vendorNote ? (
      <section className="section">
        <h2 className="label">Graphics card</h2>
        <p className="muted">{t.vendorNote}</p>
      </section>
    ) : null;
  }
  const { caps } = t.gpu;
  const power = d.gpu.powerLimitW ?? caps.powerDefaultW;
  const [coreLo, coreHi] = offsetRange(caps, "core");
  const [memLo, memHi] = offsetRange(caps, "mem");
  const setGpu = (patch: Partial<Draft["gpu"]>) => edit({ gpu: { ...d.gpu, ...patch } });

  return (
    <section className="section">
      <h2 className="label">Graphics card</h2>
      <div className="tune-now">
        <b>{t.gpu.name}</b>
        <span className="muted">
          Now: <span className="mono">{t.gpu.powerLimitW ?? caps.powerDefaultW} W</span> limit · core{" "}
          <span className="mono">{mhz(t.gpu.coreOffsetMhz)}</span> · memory <span className="mono">{mhz(t.gpu.memOffsetMhz)}</span>
        </span>
      </div>

      {caps.powerMaxW > caps.powerMinW && (
        <Range
          label="Power limit"
          value={power}
          min={caps.powerMinW}
          max={caps.powerMaxW}
          step={1}
          shown={`${power} W (${Math.round((power / caps.powerDefaultW) * 100)}%)`}
          disabled={disabled}
          onChange={(w) => setGpu({ powerLimitW: w === caps.powerDefaultW ? null : w })}
          hint={`Lower runs cooler and quieter for a little less speed. Stock is ${caps.powerDefaultW} W.`}
        />
      )}
      {caps.offsets ? (
        <>
          <Range
            label="Core clock offset"
            value={d.gpu.coreOffsetMhz}
            min={coreLo}
            max={coreHi}
            step={5}
            shown={mhz(d.gpu.coreOffsetMhz)}
            disabled={disabled}
            onChange={(v) => setGpu({ coreOffsetMhz: v })}
            hint="Start at +50 and go up in small steps; crashes or flickering mean too far."
          />
          <Range
            label="Memory clock offset"
            value={d.gpu.memOffsetMhz}
            min={memLo}
            max={memHi}
            step={25}
            shown={mhz(d.gpu.memOffsetMhz)}
            disabled={disabled}
            onChange={(v) => setGpu({ memOffsetMhz: v })}
            hint="In NVIDIA's own units (as nvidia-smi reports them). Too far shows as artifacts or lower FPS."
          />
        </>
      ) : (
        <p className="muted">Clock offsets need NVIDIA driver 555 or newer.</p>
      )}
    </section>
  );
}

function FanSection({
  t,
  d,
  edit,
  unit,
  disabled,
  busy,
  pickSet,
  deleteSet,
}: SectionProps & { unit: TempUnit; busy: boolean; pickSet: (name: string) => void; deleteSet: (name: string) => void }) {
  const [naming, setNaming] = useState<string | null>(null);
  const isNew = !t.fanSets.some((s) => s.name === d.set.name);
  const setFan = (i: number, patch: Partial<FanSetting>) =>
    edit({ set: { ...d.set, fans: d.set.fans.map((f, j) => (j === i ? { ...f, ...patch } : f)) } });
  const temps: Record<TempSource, number | null> = {
    cpu: t.cpuC,
    gpu: t.gpuC,
    gpuHotspot: t.gpuHotspotC,
    hottest: t.cpuC != null && t.gpuC != null ? Math.max(t.cpuC, t.gpuC) : (t.cpuC ?? t.gpuC),
  };

  return (
    <section className="section">
      <h2 className="label">Fans</h2>
      <ToggleRow title="FrameCulprit controls the fans" checked={d.fansOn} disabled={disabled} onChange={(fansOn) => edit({ fansOn })}>
        Off leaves every fan to the motherboard and graphics driver, as without FrameCulprit.
      </ToggleRow>

      <div className="set-row">
        {naming != null ? (
          <>
            <input
              className="input grow"
              aria-label="Name of the new set"
              value={naming}
              maxLength={40}
              autoFocus
              onChange={(e) => setNaming(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && naming.trim()) {
                  edit({ set: { ...d.set, name: naming.trim() } });
                  setNaming(null);
                } else if (e.key === "Escape") {
                  e.stopPropagation();
                  setNaming(null);
                }
              }}
            />
            <button
              type="button"
              className="btn small"
              disabled={!naming.trim() || t.fanSets.some((s) => s.name.toLowerCase() === naming.trim().toLowerCase())}
              onClick={() => {
                edit({ set: { ...d.set, name: naming.trim() } });
                setNaming(null);
              }}
            >
              Name it
            </button>
          </>
        ) : (
          <>
            <Select className="grow" aria-label="Fan set" value={isNew ? "" : d.set.name} disabled={t.keepS != null} onChange={(e) => pickSet(e.target.value)}>
              {isNew && <option value="">{d.set.name} (new)</option>}
              {t.fanSets.map((s) => (
                <option key={s.name} value={s.name}>
                  {s.name}
                </option>
              ))}
            </Select>
            <button type="button" className="btn small" onClick={() => setNaming(newSetName(t.fanSets))}>
              New set
            </button>
            {t.fanSets.length > 1 && !isNew && (
              <button type="button" className="btn small" disabled={busy || t.keepS != null} onClick={() => deleteSet(d.set.name)}>
                Delete
              </button>
            )}
          </>
        )}
      </div>
      <p className="muted">
        {t.fanSetFromProfile
          ? `The running game's profile uses "${t.fanSet}" now. Applying here switches to the set shown.`
          : "A game's profile can switch to another set while it runs."}
      </p>

      {d.set.fans.map((s, i) => {
        const fan = t.fans.find((f) => f.id === s.fanId);
        return fan ? (
          <FanCard
            key={s.fanId}
            fan={fan}
            s={s}
            nowC={temps[s.source]}
            unit={unit}
            disabled={disabled || !d.fansOn}
            onChange={(patch) => setFan(i, patch)}
          />
        ) : null;
      })}
    </section>
  );
}

function FanCard({
  fan,
  s,
  nowC,
  unit,
  disabled,
  onChange,
}: {
  fan: FanView;
  s: FanSetting;
  nowC: number | null;
  unit: TempUnit;
  disabled: boolean;
  onChange: (patch: Partial<FanSetting>) => void;
}) {
  const toC = (v: number) => (unit === "f" ? ((v - 32) * 5) / 9 : v);
  return (
    <div className="fan-card">
      <div className="fan-head">
        <b>{fan.name}</b>
        <span className="mono muted">
          {fan.rpm != null ? `${fan.rpm.toLocaleString()} RPM` : "— RPM"} · {fan.pct ?? "—"}%
        </span>
        {fan.controlled && <span className="pill-tag">FrameCulprit</span>}
      </div>
      <Segmented<FanMode>
        label={`${fan.name} mode`}
        value={s.mode}
        disabled={disabled}
        onChange={(mode) => onChange({ mode })}
        options={[
          { value: "auto", label: "Auto" },
          { value: "fixed", label: "Fixed" },
          { value: "curve", label: "Curve" },
        ]}
      />
      {s.mode === "auto" && <p className="muted">The {fan.group === "gpu" ? "graphics driver" : "motherboard"} decides, as without FrameCulprit.</p>}
      {s.mode === "fixed" && (
        <Range
          label="Speed"
          value={Math.max(s.fixedPct, fan.minPct)}
          min={fan.minPct}
          max={fan.maxPct}
          step={1}
          shown={`${Math.max(s.fixedPct, fan.minPct)}%`}
          disabled={disabled}
          onChange={(fixedPct) => onChange({ fixedPct })}
          hint={`Goes to 100% above ${tempShort(s.criticalC, unit)} (${SOURCE_LABEL[s.source]}).`}
        />
      )}
      {s.mode === "curve" && (
        <>
          <Select
            aria-label={`${fan.name} follows`}
            value={s.source}
            disabled={disabled}
            onChange={(e) => {
              const source = e.target.value as TempSource;
              onChange({ source, points: defaultCurve(source), criticalC: defaultCritical(source) });
            }}
          >
            {(Object.keys(SOURCE_LABEL) as TempSource[]).map((k) => (
              <option key={k} value={k}>
                Follows: {SOURCE_LABEL[k]}
              </option>
            ))}
          </Select>
          <FanCurveEditor
            points={s.points}
            onChange={(points) => onChange({ points })}
            nowC={nowC}
            minPct={Math.max(s.minPct, fan.minPct)}
            criticalC={s.criticalC}
            unit={unit}
            label={`${fan.name} curve`}
            disabled={disabled}
          />
          <div className="thresholds">
            <label className="threshold">
              Never below
              <NumberField min={fan.minPct} max={100} value={s.minPct} disabled={disabled} onCommit={(v) => v != null && onChange({ minPct: v })} />
              %
            </label>
            <label className="threshold">
              100% at
              <NumberField
                min={Math.round(toUnit(CRITICAL_C[0], unit))}
                max={Math.round(toUnit(CRITICAL_C[1], unit))}
                value={Math.round(toUnit(s.criticalC, unit))}
                disabled={disabled}
                onCommit={(v) => v != null && onChange({ criticalC: Math.round(toC(v)) })}
              />
              {unitSymbol(unit)}
            </label>
          </div>
        </>
      )}
    </div>
  );
}
