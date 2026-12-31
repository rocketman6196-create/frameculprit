import { useEffect, useState } from "react";
import type { SessionReport } from "../bindings/SessionReport";
import type { SessionReportView } from "../bindings/SessionReportView";
import { compareReports, deleteSession, revealReportFile, saveShareCard, sessionReport } from "../lib/backend";
import { DASH, fileName, fps, tempShort } from "../lib/format";
import { duration, reportTitle, verdictSummary, when } from "../lib/sessions";
import { copyImage, hardwareLine, renderShareCard } from "../lib/sharecard";
import { useSettings, useStore } from "../lib/store";
import { Modal } from "../ui/Modal";
import { Tile } from "../ui/primitives";
import { PercentileChart } from "./PercentileChart";
import { SessionTimeline } from "./SessionTimeline";
import { errorText, reported } from "../lib/errors";

/** A session report (or a benchmark run saved before 1.2.0), compared with the previous run of the same game (or a run picked for A/B). */
export function ReportDialog() {
  const id = useStore((s) => s.reportId);
  const compareWith = useStore((s) => s.compareWith);
  const setId = useStore((s) => s.setReportId);
  const unit = useSettings().tempUnit;
  const accent = useSettings().accent;
  const [view, setView] = useState<SessionReportView | null | "missing">(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [note, setNote] = useState<string | null>(null);

  useEffect(() => {
    setView(null);
    setLoadError(null);
    setConfirmDelete(false);
    setNote(null);
    if (id == null) return;
    let live = true;
    (compareWith != null ? compareReports(id, compareWith) : sessionReport(id))
      .then((v) => live && setView(v ?? "missing"))
      .catch((e) => live && setLoadError(errorText(e)));
    return () => {
      live = false;
    };
  }, [id, compareWith]);

  if (id == null) return null;
  const close = () => setId(null);
  if (loadError) {
    return (
      <Modal title="Report" onClose={close}>
        <p className="c-warn" role="alert">
          This report couldn't be opened. {loadError}
        </p>
      </Modal>
    );
  }
  if (view === null) return <Modal title="Report" onClose={close}><p className="muted">Loading…</p></Modal>;
  if (view === "missing") return <Modal title="Report" onClose={close}><p className="muted">This run isn't in the history any more.</p></Modal>;

  const r = view.report;
  const prev = view.previous;
  const bench = r.kind === "benchmark";
  const perHour = r.frames > 0 && r.durationS > 0 ? (r.stutters / (r.durationS / 3600)).toFixed(0) : null;
  const flash = (text: string) => {
    setNote(text);
    setTimeout(() => setNote(null), 3000);
  };
  const share = (how: "copy" | "save") =>
    renderShareCard(r, accent)
      .then(async (blob) => {
        if (how === "copy") {
          await copyImage(blob);
          flash("Image copied. Paste it into Discord, Reddit or anywhere else.");
        } else {
          const path = await saveShareCard(new Uint8Array(await blob.arrayBuffer()), r.gameName);
          flash(`Saved to ${path}`);
        }
      })
      .catch((e) => flash(errorText(e)));

  return (
    <Modal title={reportTitle(r)} onClose={close} wide>
      <div className="report-meta">
        {when(r.startedMs)} · {bench ? (r.label ?? "Benchmark") : duration(r.durationS)}
        {r.profile && <> · Profile: {r.profile}</>}
        {verdictSummary(r.verdict, r.verdictShare) && <> · {verdictSummary(r.verdict, r.verdictShare)}</>}
      </div>

      {r.frames === 0 ? (
        <p className="muted">Frame timing was off for this session, so there are no FPS numbers. Temperatures and RAM are below.</p>
      ) : (
        <div className="tiles report-tiles">
          <Tile
            label="Average"
            value={fps(r.avgFps)}
            unit="fps"
            caption={r.renderedFps != null ? `${fps(r.renderedFps)} rendered` : undefined}
            explain={
              r.renderedFps != null
                ? "Average FPS on screen over the whole run, with the frames Frame Generation added. The lows and stutters are of rendered frames."
                : "Average FPS over the whole run."
            }
          />
          <Tile label="1% low" value={fps(r.low1Fps)} unit="fps" explain="The frame rate of the slowest 1% of frames." />
          <Tile label="0.1% low" value={fps(r.low01Fps)} unit="fps" explain="The rarest, worst hitches." />
          <Tile
            label="Stutters"
            value={String(r.stutters)}
            caption={perHour && !bench ? `${perHour} per hour` : undefined}
            explain="Frames that took more than 2.5× the usual time."
          />
        </div>
      )}

      {!bench && <SessionTimeline id={r.id} stutters={r.stutters} unit={unit} />}

      <dl className="status-list report-list">
        {r.stutters > 0 && !bench && (
          <>
            <dt>Stutter causes</dt>
            <dd>{view.causesText || "Not matched (FrameCulprit wasn't sampling)"}</dd>
          </>
        )}
        <dt>Peak temperatures</dt>
        <dd>
          CPU {tempShort(r.cpuPeakC, unit)} · GPU {tempShort(r.gpuPeakC, unit)}
        </dd>
        <dt>RAM peak</dt>
        <dd>
          {r.ramPeakMb != null ? `${(r.ramPeakMb / 1024).toFixed(1)} GB (${Math.round(r.ramPeakPct ?? 0)}%)` : DASH}
          {r.gameRamPeakMb != null && ` · game ${(r.gameRamPeakMb / 1024).toFixed(1)} GB`}
        </dd>
        {(hardwareLine(r) || r.env.windows || r.env.gameVersion) && (
          <>
            <dt>Ran on</dt>
            <dd>
              {[hardwareLine(r), r.env.windows, r.env.gameVersion && `game ${r.env.gameVersion}`].filter(Boolean).join(" · ")}
            </dd>
          </>
        )}
        {r.files.length > 0 && (
          <>
            <dt>{bench ? "Frame times and sensors" : "Sensor log"}</dt>
            <dd className="file-list">
              {r.files.map((f, i) => (
                <button key={f} type="button" className="fix-link" onClick={() => revealReportFile(r.id, i).catch((e) => flash(errorText(e)))}>
                  {fileName(f)} · Show in folder →
                </button>
              ))}
            </dd>
          </>
        )}
      </dl>

      {prev ? (
        <Comparison view={view} prev={prev} />
      ) : (
        <p className="muted">
          This is the first saved {bench ? "benchmark" : "session"} of {r.gameName}. The next one will be compared with it.
        </p>
      )}

      {note && <p className="report-note">{note}</p>}
      <div className="dialog-actions">
        <button
          type="button"
          className={`btn ${confirmDelete ? "danger" : ""}`}
          onClick={() =>
            confirmDelete
              ? deleteSession(r.id)
                  .then(close)
                  .catch(reported)
              : setConfirmDelete(true)
          }
        >
          {confirmDelete ? "Delete it for good" : bench ? "Delete this benchmark" : "Delete this session"}
        </button>
        <span className="spacer" />
        {r.frames > 0 && (
          <>
            <button type="button" className="btn" onClick={() => share("copy")}>
              Copy image
            </button>
            <button type="button" className="btn" onClick={() => share("save")}>
              Save image
            </button>
          </>
        )}
        <button type="button" className="btn primary" onClick={close}>
          Done
        </button>
      </div>
    </Modal>
  );
}

function Comparison({ view, prev }: { view: SessionReportView; prev: SessionReport }) {
  const r = view.report;
  const picked = useStore((s) => s.compareWith) != null;
  return (
    <>
      <div className="label">
        Compared with {picked ? `${reportTitle(prev)}, ` : ""}
        {when(prev.startedMs)}
      </div>
      <table className="evidence comparison">
        <thead>
          <tr>
            <th scope="col" />
            <th scope="col">This run</th>
            <th scope="col">{picked ? "Other run" : "Last time"}</th>
            <th scope="col">Change</th>
          </tr>
        </thead>
        <tbody>
          {view.comparison.map((c) => (
            <tr key={c.label}>
              <td>{c.label}</td>
              <td className="mono">{c.current}</td>
              <td className="mono">{c.previous}</td>
              <td className={`mono ${c.better === true ? "c-good" : c.better === false ? "c-warn" : "muted"}`}>
                {c.change ?? DASH}
                {c.better === true ? " better" : c.better === false ? " worse" : ""}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
      {view.changes.length > 0 && (
        <div className="changes">
          <div className="tile-label">What changed in between</div>
          <ul>
            {view.changes.map((c) => (
              <li key={c}>{c}</li>
            ))}
          </ul>
        </div>
      )}
      {r.framePcts.length > 0 && prev.framePcts.length > 0 && (
        <PercentileChart a={r.framePcts} b={prev.framePcts} aLabel="This run" bLabel={picked ? "Other run" : "Last time"} />
      )}
    </>
  );
}
