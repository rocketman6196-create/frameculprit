import type { DlssMode } from "../bindings/DlssMode";
import type { DlssStatus } from "../bindings/DlssStatus";
import type { FramesView } from "../bindings/FramesView";
import { dlssCancel, dlssClear, dlssMeasure } from "../lib/backend";
import { DLSS_DOUBT, DLSS_ROWS, dlssGain } from "../lib/dlss";
import { reported } from "../lib/errors";
import { EXPLAIN } from "../lib/explain";
import { DASH, fps } from "../lib/format";
import { when } from "../lib/sessions";
import { hint } from "../ui/hint";
import { Card, CardHead } from "../ui/primitives";

/** FPS without DLSS, with it, and with Frame Generation: measured one after the other, shown side by side. */
export function DlssCard({ dlss, frames, playing }: { dlss: DlssStatus; frames: FramesView | null; playing: boolean }) {
  const { results, measuring } = dlss;
  const timed = frames?.state === "capturing" || frames?.state === "paused";
  const measure = (mode: DlssMode) => dlssMeasure(mode).catch(reported);

  return (
    <Card className="dlss">
      <CardHead
        label="DLSS comparison"
        sub={<span {...hint(EXPLAIN.dlss)}>{dlss.gameName ?? "Start a game to measure it"}</span>}
        right={
          results.length > 0 && !measuring ? (
            <button type="button" className="fix-link muted" onClick={() => dlssClear().catch(reported)}>
              Clear results
            </button>
          ) : null
        }
      />
      <p className="dlss-how">
        Set one row's mode in the game, press Measure and go back to the game. Stay in the same spot for all three. It works
        for FSR and XeSS too.
      </p>
      <table className="evidence dlss-table">
        <thead>
          <tr>
            <th scope="col">Mode</th>
            <th scope="col" {...hint(EXPLAIN.dlssShown)}>
              FPS on screen
            </th>
            <th scope="col" {...hint(EXPLAIN.frameGen)}>
              Rendered
            </th>
            <th scope="col" {...hint(EXPLAIN.low1)}>
              1% low
            </th>
            <th scope="col" {...hint(EXPLAIN.dlssGain)}>
              Gain
            </th>
            <th scope="col">
              <span className="sr-only">Measure</span>
            </th>
          </tr>
        </thead>
        <tbody>
          {DLSS_ROWS.map(({ mode, label, set }) => {
            const r = results.find((x) => x.mode === mode);
            const running = measuring?.mode === mode ? measuring : null;
            return (
              <tr key={mode} className={r ? "met" : ""}>
                <td>
                  {label}
                  <small>{r ? when(r.measuredMs) : set}</small>
                  {r?.doubt && <small className="c-warn">{DLSS_DOUBT[r.doubt]}</small>}
                </td>
                <td className="mono">{fps(r?.fps)}</td>
                <td className="mono">{r ? fps(r.renderedFps ?? r.fps) : DASH}</td>
                <td className="mono">{fps(r?.low1Fps)}</td>
                <td className="mono">{dlssGain(results, mode) ?? DASH}</td>
                <td className="dlss-action">
                  {running ? (
                    <>
                      <span role="status">
                        {running.countdown
                          ? `Go to the game: ${Math.ceil(running.leftS)}`
                          : `Measuring: ${Math.ceil(running.leftS)} s`}
                      </span>
                      <button type="button" className="btn small" onClick={() => dlssCancel().catch(reported)}>
                        Cancel
                      </button>
                    </>
                  ) : (
                    <button
                      type="button"
                      className="btn small"
                      disabled={!playing || !timed || measuring != null}
                      aria-label={`Measure ${label}`}
                      onClick={() => measure(mode)}
                    >
                      {r ? "Measure again" : "Measure"}
                    </button>
                  )}
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
      {dlss.message ? (
        <p className="dlss-how c-warn" role="alert">
          {dlss.message}
        </p>
      ) : (
        playing &&
        !timed && <p className="dlss-how">Measuring needs frame timing, which isn't running. The Frames card says why.</p>
      )}
    </Card>
  );
}
