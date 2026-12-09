import type { Missing } from "../bindings/Missing";
import type { Reading } from "../bindings/Reading";
import type { Status } from "../bindings/Status";
import type { TempUnit } from "../bindings/TempUnit";
import { EXPLAIN, MISSING_SHORT, MISSING_TEXT, throttleHint } from "../lib/explain";
import { relaunchAsAdmin } from "../lib/backend";
import { tempShort, toUnit, unitSymbol } from "../lib/format";
import { useStore } from "../lib/store";
import { AnimatedNumber } from "../ui/AnimatedNumber";
import { TempBar } from "../ui/bars";
import { hint } from "../ui/hint";
import { reported } from "../lib/errors";

type Props = {
  temp: Reading;
  peakC: number | null;
  status: Status | null;
  throttleC: number;
  throttleMeasured: boolean;
  unit: TempUnit;
  explain: string;
};

/** Big temperature, session peak and the temperature bar, shared by the CPU and GPU cards. */
export function TempHeadline({ temp, peakC, status, throttleC, throttleMeasured, unit, explain }: Props) {
  const value = temp.value == null ? null : toUnit(temp.value, unit);
  const throttleText = tempShort(throttleC, unit);

  return (
    <>
      <div className="headline">
        <div {...hint(temp.missing ? MISSING_TEXT[temp.missing] : explain)}>
          <AnimatedNumber value={value} className={`big ${value == null ? "missing" : ""}`} />
          <span className="unit">{unitSymbol(unit)}</span>
        </div>
        <div className="peak" {...hint(EXPLAIN.peak)}>
          Peak
          <br />
          <span className="mono">{tempShort(peakC, unit)}</span>
        </div>
      </div>

      <TempBar
        tempC={temp.value}
        peakC={peakC}
        throttleC={throttleC}
        status={status}
        throttleLabel={`Throttle ${throttleMeasured ? "" : "~"}${throttleText}`}
        throttleExplain={throttleHint(throttleMeasured, throttleText)}
      />

      <div className="note">{temp.missing && <MissingAction reason={temp.missing} />}</div>
    </>
  );
}

/** Short explanation under a missing value; the admin case is a button that fixes it. */
export function MissingAction({ reason }: { reason: Missing }) {
  const go = useStore((s) => s.go);
  if (reason === "needsAdmin") {
    return (
      <button type="button" className="fix-link" onClick={() => relaunchAsAdmin().catch(reported)}>
        {MISSING_SHORT.needsAdmin} →
      </button>
    );
  }
  if (reason === "needsPawnIo" || reason === "driverDisabled") {
    return (
      <button type="button" className="fix-link" onClick={() => go("settings", "hardware")}>
        {MISSING_SHORT[reason]} →
      </button>
    );
  }
  return <span>{MISSING_SHORT[reason]}</span>;
}
